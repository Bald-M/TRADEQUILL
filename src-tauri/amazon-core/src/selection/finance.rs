//! 6.3 微小市场财务门槛：毛利率、净利率、回款周期。
//!
//! 毛利/净利口径尚未统一（总览第 12 节第 8 项【待确认】）：工作流用
//! 「净销售额 − 到岸成本」，02 用「售价 − 盈亏平衡点」。这里两种口径都算，
//! 结论一致时直接给出，不一致时交人判断，不擅自定口径。

use rust_decimal::Decimal;

use super::{line, non_negative, ratio, rule_number, MarketTier, RuleStatus};
use crate::calc::{Breakdown, Calculation};
use crate::error::CoreError;
use crate::money::Money;
use crate::params::ParamSnapshot;

/// 一种口径下的单件收入、毛利对应的成本、净利润（同一币种）。
#[derive(Debug, Clone, PartialEq)]
pub struct MarginInput {
    /// 工作流口径为净销售额，02 口径为售价
    pub revenue: Money,
    /// 工作流口径为到岸成本，02 口径为盈亏平衡点
    pub gross_cost: Money,
    pub net_profit: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FinanceInput {
    pub tier: MarketTier,
    /// 工作流口径：毛利额 = 净销售额 − 到岸成本
    pub workflow: MarginInput,
    /// 02 口径：毛利 = 售价 − 盈亏平衡点
    pub break_even: MarginInput,
    pub payback_days: Decimal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarginResult {
    pub gross_margin: Decimal,
    pub net_margin: Decimal,
    pub passes: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FinanceResult {
    /// 只有微小市场套用该门槛；小市场按单位经济模型和综合评分判断
    pub applies: bool,
    pub workflow: Option<MarginResult>,
    pub break_even: Option<MarginResult>,
    pub payback_ok: Option<bool>,
    pub status: RuleStatus,
    pub reasons: Vec<String>,
}

pub fn micro_finance(
    input: &FinanceInput,
    params: &ParamSnapshot,
) -> Result<Calculation<FinanceResult>, CoreError> {
    let mut breakdown = Breakdown {
        as_of: params.as_of(),
        lines: Vec::new(),
    };
    if input.tier != MarketTier::Micro {
        return Ok(Calculation {
            result: FinanceResult {
                applies: false,
                workflow: None,
                break_even: None,
                payback_ok: None,
                status: RuleStatus::Pass,
                reasons: vec!["非微小市场，不套用微小市场财务门槛".into()],
            },
            breakdown,
        });
    }

    let mut gross_refs = Vec::new();
    let gross_min = rule_number(params, "micro_gross_margin_min", &mut gross_refs)?;
    let mut net_refs = Vec::new();
    let net_min = rule_number(params, "micro_net_margin_min", &mut net_refs)?;
    let mut evaluate = |name: &str, margin: &MarginInput| -> Result<MarginResult, CoreError> {
        let gross = margin.revenue.checked_sub(margin.gross_cost)?;
        if margin.net_profit.currency != margin.revenue.currency {
            return Err(CoreError::CurrencyMismatch {
                left: margin.revenue.currency,
                right: margin.net_profit.currency,
            });
        }
        let field = format!("{name}.revenue");
        let gross_margin = ratio(&field, gross.amount, margin.revenue.amount)?;
        let net_margin = ratio(&field, margin.net_profit.amount, margin.revenue.amount)?;
        breakdown.lines.push(line(
            &format!("{name}毛利率"),
            gross_margin,
            "比例",
            gross_refs.clone(),
        ));
        breakdown.lines.push(line(
            &format!("{name}净利率"),
            net_margin,
            "比例",
            net_refs.clone(),
        ));
        Ok(MarginResult {
            gross_margin,
            net_margin,
            passes: gross_margin >= gross_min && net_margin >= net_min,
        })
    };
    let workflow = evaluate("工作流口径", &input.workflow)?;
    let break_even = evaluate("02 口径", &input.break_even)?;

    non_negative("payback_days", input.payback_days)?;
    let mut payback_refs = Vec::new();
    let payback_max = rule_number(params, "micro_payback_days_max", &mut payback_refs)?;
    let payback_ok = input.payback_days <= payback_max;
    breakdown
        .lines
        .push(line("回款周期", input.payback_days, "天", payback_refs));

    let mut reasons = Vec::new();
    if !payback_ok {
        reasons.push(format!(
            "回款周期 {} 天超过上限 {payback_max} 天",
            input.payback_days
        ));
    }
    let margin_status = match (workflow.passes, break_even.passes) {
        (true, true) => RuleStatus::Pass,
        (false, false) => {
            reasons.push("两种口径的毛利率或净利率都未达标".into());
            RuleStatus::Exclude
        }
        _ => {
            reasons.push("两种毛利/净利口径结论不同，口径待确认，需人工判断".into());
            RuleStatus::Review
        }
    };
    let status = if payback_ok {
        margin_status
    } else {
        RuleStatus::Exclude
    };
    Ok(Calculation {
        result: FinanceResult {
            applies: true,
            workflow: Some(workflow),
            break_even: Some(break_even),
            payback_ok: Some(payback_ok),
            status,
            reasons,
        },
        breakdown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::Currency;
    use crate::selection::tests::{d, snapshot};

    fn margin(revenue: &str, cost: &str, net: &str) -> MarginInput {
        let usd = |v: &str| Money::new(d(v), Currency::Usd);
        MarginInput {
            revenue: usd(revenue),
            gross_cost: usd(cost),
            net_profit: usd(net),
        }
    }

    fn input(workflow: MarginInput, break_even: MarginInput, days: &str) -> FinanceInput {
        FinanceInput {
            tier: MarketTier::Micro,
            workflow,
            break_even,
            payback_days: d(days),
        }
    }

    fn run(input: &FinanceInput) -> FinanceResult {
        micro_finance(input, &snapshot()).unwrap().result
    }

    #[test]
    fn margin_boundaries() {
        let ok = margin("100", "50", "30");
        assert_eq!(
            run(&input(ok.clone(), ok.clone(), "60")).status,
            RuleStatus::Pass
        );
        let low_gross = margin("100", "50.01", "30");
        assert!(
            !run(&input(low_gross.clone(), low_gross, "60"))
                .workflow
                .unwrap()
                .passes
        );
        let low_net = margin("100", "50", "29.99");
        let r = run(&input(low_net.clone(), low_net, "60"));
        assert_eq!(r.status, RuleStatus::Exclude);
        assert!(!r.break_even.unwrap().passes);
    }

    #[test]
    fn payback_boundaries() {
        let ok = margin("100", "40", "35");
        assert_eq!(
            run(&input(ok.clone(), ok.clone(), "60")).status,
            RuleStatus::Pass
        );
        let late = run(&input(ok.clone(), ok, "61"));
        assert_eq!(late.payback_ok, Some(false));
        assert_eq!(late.status, RuleStatus::Exclude);
        // 回款超限时，利润未达标的原因也要列出。
        let poor = margin("100", "60", "10");
        let both = run(&input(poor.clone(), poor, "61"));
        assert_eq!(both.status, RuleStatus::Exclude);
        assert_eq!(both.reasons.len(), 2);
    }

    #[test]
    fn calibers_disagree_needs_review() {
        // 工作流口径毛利率 55%，02 口径毛利率 45%。
        let r = run(&input(
            margin("100", "45", "31"),
            margin("100", "55", "31"),
            "30",
        ));
        assert!(r.workflow.unwrap().passes);
        assert!(!r.break_even.unwrap().passes);
        assert_eq!(r.status, RuleStatus::Review);
    }

    #[test]
    fn small_market_does_not_apply() {
        let mut i = input(margin("100", "90", "1"), margin("100", "90", "1"), "200");
        i.tier = MarketTier::Small;
        let r = run(&i);
        assert!(!r.applies);
        assert_eq!(r.status, RuleStatus::Pass);
    }

    #[test]
    fn rejects_zero_revenue_and_mixed_currency() {
        let zero = margin("0", "0", "0");
        assert!(micro_finance(&input(zero.clone(), zero, "1"), &snapshot()).is_err());
        let mut mixed = margin("100", "40", "35");
        mixed.gross_cost = Money::new(d("40"), Currency::Cny);
        assert!(matches!(
            micro_finance(&input(mixed, margin("100", "40", "35"), "1"), &snapshot()),
            Err(CoreError::CurrencyMismatch { .. })
        ));
    }
}
