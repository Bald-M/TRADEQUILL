//! 6.3 敏感性测试：售价、广告、退货、头程、采购、汇率、销量同时按参数变动后的单位经济。
//!
//! 各项单件成本由成本引擎（02）算好后传入，这里只做冲击和汇总；
//! 人民币成本按快照里生效的汇率换成美元。

use rust_decimal::Decimal;

use super::{invalid, line, non_negative, ratio, rule_number};
use crate::calc::{Breakdown, Calculation};
use crate::error::CoreError;
use crate::money::{exchange_rate_key, Currency, Money};
use crate::params::ParamSnapshot;

/// 单件经济的组成。美元项用 USD，采购和头程用 CNY。
#[derive(Debug, Clone, PartialEq)]
pub struct SensitivityInput {
    pub price: Money,
    pub monthly_units: Decimal,
    /// 佣金比例，按售价计
    pub referral_rate: Decimal,
    pub fba_fee: Money,
    pub ad_cost_per_unit: Money,
    /// 退货率（0.05 = 5%）
    pub return_rate: Decimal,
    /// 每发生一次退货的损失
    pub loss_per_return: Money,
    /// 其他单件费用（仓储分摊等）
    pub other_cost_per_unit: Money,
    pub purchase_cost: Money,
    pub first_leg_cost: Money,
}

/// 一种情景下的单件利润与月利润（美元）。
#[derive(Debug, Clone, PartialEq)]
pub struct UnitEconomics {
    pub price: Money,
    pub exchange_rate: Decimal,
    pub unit_cost: Money,
    pub unit_profit: Money,
    pub net_margin: Decimal,
    pub monthly_units: Decimal,
    pub monthly_profit: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SensitivityResult {
    pub base: UnitEconomics,
    /// 七项冲击同时作用后的结果
    pub stressed: UnitEconomics,
}

struct Shocks {
    price: Decimal,
    ad: Decimal,
    return_pp: Decimal,
    first_leg: Decimal,
    purchase: Decimal,
    fx: Decimal,
    volume: Decimal,
}

impl Shocks {
    const NONE: Self = Self {
        price: Decimal::ZERO,
        ad: Decimal::ZERO,
        return_pp: Decimal::ZERO,
        first_leg: Decimal::ZERO,
        purchase: Decimal::ZERO,
        fx: Decimal::ZERO,
        volume: Decimal::ZERO,
    };
}

fn amount(field: &str, money: Money, currency: Currency) -> Result<Decimal, CoreError> {
    if money.currency != currency {
        return Err(invalid(
            field,
            format!("需要 {currency}，实际为 {}", money.currency),
        ));
    }
    non_negative(field, money.amount)?;
    Ok(money.amount)
}

fn economics(
    input: &SensitivityInput,
    rate: Decimal,
    shocks: &Shocks,
) -> Result<UnitEconomics, CoreError> {
    let one = Decimal::ONE;
    let price = amount("price", input.price, Currency::Usd)? * (one + shocks.price);
    let fba = amount("fba_fee", input.fba_fee, Currency::Usd)?;
    let ad = amount("ad_cost_per_unit", input.ad_cost_per_unit, Currency::Usd)? * (one + shocks.ad);
    let loss = amount("loss_per_return", input.loss_per_return, Currency::Usd)?;
    let other = amount(
        "other_cost_per_unit",
        input.other_cost_per_unit,
        Currency::Usd,
    )?;
    let purchase =
        amount("purchase_cost", input.purchase_cost, Currency::Cny)? * (one + shocks.purchase);
    let first_leg =
        amount("first_leg_cost", input.first_leg_cost, Currency::Cny)? * (one + shocks.first_leg);
    let return_rate = input.return_rate + shocks.return_pp;
    let rate = rate * (one + shocks.fx);
    if rate <= Decimal::ZERO {
        return Err(invalid(
            "exchange_rate",
            format!("冲击后汇率必须为正，实际为 {rate}"),
        ));
    }

    let referral = price * input.referral_rate;
    let unit_cost =
        referral + fba + ad + return_rate * loss + other + (purchase + first_leg) / rate;
    let unit_profit = price - unit_cost;
    let monthly_units = input.monthly_units * (one + shocks.volume);
    Ok(UnitEconomics {
        price: Money::new(price, Currency::Usd),
        exchange_rate: rate,
        unit_cost: Money::new(unit_cost, Currency::Usd),
        unit_profit: Money::new(unit_profit, Currency::Usd),
        net_margin: ratio("price", unit_profit, price)?,
        monthly_units,
        monthly_profit: Money::new(unit_profit * monthly_units, Currency::Usd),
    })
}

pub fn sensitivity(
    input: &SensitivityInput,
    params: &ParamSnapshot,
) -> Result<Calculation<SensitivityResult>, CoreError> {
    non_negative("monthly_units", input.monthly_units)?;
    for (field, value) in [
        ("referral_rate", input.referral_rate),
        ("return_rate", input.return_rate),
    ] {
        non_negative(field, value)?;
        if value > Decimal::ONE {
            return Err(invalid(field, format!("比例不能超过 1，实际为 {value}")));
        }
    }
    let (rate, rate_ref) = params.number(&exchange_rate_key())?;
    if rate <= Decimal::ZERO {
        return Err(CoreError::InvalidParamValue {
            key: exchange_rate_key(),
            reason: format!("汇率必须为正，实际为 {rate}"),
        });
    }

    let mut refs = Vec::new();
    let shocks = Shocks {
        price: rule_number(params, "sensitivity_price_change", &mut refs)?,
        ad: rule_number(params, "sensitivity_ad_change", &mut refs)?,
        return_pp: rule_number(params, "sensitivity_return_rate_pp", &mut refs)?,
        first_leg: rule_number(params, "sensitivity_first_leg_change", &mut refs)?,
        purchase: rule_number(params, "sensitivity_purchase_change", &mut refs)?,
        fx: rule_number(params, "sensitivity_fx_change", &mut refs)?,
        volume: rule_number(params, "sensitivity_volume_change", &mut refs)?,
    };
    let base = economics(input, rate, &Shocks::NONE)?;
    let stressed = economics(input, rate, &shocks)?;

    let mut stressed_refs = refs.clone();
    stressed_refs.push(rate_ref.clone());
    let lines = vec![
        line(
            "基准单件利润",
            base.unit_profit.amount,
            "USD",
            vec![rate_ref.clone()],
        ),
        line(
            "基准月利润",
            base.monthly_profit.amount,
            "USD",
            vec![rate_ref.clone()],
        ),
        line(
            "压力售价",
            stressed.price.amount,
            "USD",
            vec![refs[0].clone()],
        ),
        line(
            "压力汇率",
            stressed.exchange_rate,
            "CNY/USD",
            vec![rate_ref.clone(), refs[5].clone()],
        ),
        line(
            "压力单件成本（佣金、配送、广告、退货、其他、采购与头程）",
            stressed.unit_cost.amount,
            "USD",
            refs[..6]
                .iter()
                .cloned()
                .chain([rate_ref.clone()])
                .collect(),
        ),
        line(
            "压力月销量",
            stressed.monthly_units,
            "件",
            vec![refs[6].clone()],
        ),
        line(
            "压力单件利润",
            stressed.unit_profit.amount,
            "USD",
            stressed_refs.clone(),
        ),
        line(
            "压力月利润",
            stressed.monthly_profit.amount,
            "USD",
            stressed_refs,
        ),
    ];
    Ok(Calculation {
        result: SensitivityResult { base, stressed },
        breakdown: Breakdown {
            as_of: params.as_of(),
            lines,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::ParamValue;
    use crate::selection::tests::{d, snapshot, snapshot_with};

    fn usd(v: &str) -> Money {
        Money::new(d(v), Currency::Usd)
    }

    fn cny(v: &str) -> Money {
        Money::new(d(v), Currency::Cny)
    }

    fn input() -> SensitivityInput {
        SensitivityInput {
            price: usd("20"),
            monthly_units: d("1000"),
            referral_rate: d("0.15"),
            fba_fee: usd("4"),
            ad_cost_per_unit: usd("2"),
            return_rate: d("0.05"),
            loss_per_return: usd("10"),
            other_cost_per_unit: usd("0.5"),
            purchase_cost: cny("21.6"),
            first_leg_cost: cny("7.2"),
        }
    }

    #[test]
    fn base_and_all_shocks_applied_together() {
        let r = sensitivity(&input(), &snapshot()).unwrap().result;
        // 基准：3 + 4 + 2 + 0.5 + 0.5 + (21.6 + 7.2) / 7.2 = 14
        assert_eq!(r.base.unit_cost, usd("14"));
        assert_eq!(r.base.unit_profit, usd("6"));
        assert_eq!(r.base.net_margin, d("0.3"));
        assert_eq!(r.base.monthly_profit, usd("6000"));
        // 压力：售价 19，佣金 2.85，广告 2.4，退货 0.07 × 10，头程 8.64，采购 23.76，汇率 6.984。
        let s = &r.stressed;
        assert_eq!(s.price, usd("19.00"));
        assert_eq!(s.exchange_rate, d("6.984"));
        let expected_cost = d("2.85")
            + d("4")
            + d("2.4")
            + d("0.7")
            + d("0.5")
            + (d("23.76") + d("8.64")) / d("6.984");
        assert_eq!(s.unit_cost, usd(&expected_cost.to_string()));
        assert_eq!(s.monthly_units, d("700"));
        assert_eq!(
            s.monthly_profit.amount,
            (d("19") - expected_cost) * d("700")
        );
        assert!(s.unit_profit.amount < r.base.unit_profit.amount);
    }

    #[test]
    fn shocks_are_params() {
        let params = snapshot_with("sensitivity_volume_change", ParamValue::Number(d("-0.5")));
        let r = sensitivity(&input(), &params).unwrap();
        assert_eq!(r.result.stressed.monthly_units, d("500"));
        let units = r
            .breakdown
            .lines
            .iter()
            .find(|l| l.item == "压力月销量")
            .unwrap();
        assert_eq!(units.params[0].id, "sensitivity_volume_change.new");
    }

    #[test]
    fn rejects_wrong_currency_and_bad_ratios() {
        let mut wrong = input();
        wrong.purchase_cost = usd("3");
        assert!(sensitivity(&wrong, &snapshot()).is_err());
        let mut bad = input();
        bad.return_rate = d("1.01");
        assert!(sensitivity(&bad, &snapshot()).is_err());
        let mut zero_price = input();
        zero_price.price = usd("0");
        assert!(sensitivity(&zero_price, &snapshot()).is_err());
    }
}
