//! 6.1 市场分层与进入目标。

use rust_decimal::Decimal;

use super::{line, non_negative, rule_number, RuleStatus};
use crate::calc::{Breakdown, Calculation};
use crate::error::CoreError;
use crate::params::ParamSnapshot;

/// 最小精准类目 Top100 的 30 天销量（件），同一数据源和口径。
#[derive(Debug, Clone, PartialEq)]
pub struct MarketInput {
    pub top100_monthly_units: Decimal,
    pub rank5_monthly_units: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketTier {
    /// 中大市场：不研究
    MidLarge,
    /// 小市场：优先研究
    Small,
    /// 微小市场：必须通过 6.3 的财务门槛
    Micro,
}

/// 三档销售情景（月销量）。
#[derive(Debug, Clone, PartialEq)]
pub struct Scenarios {
    pub conservative: Decimal,
    pub target: Decimal,
    pub upside: Decimal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarketResult {
    pub tier: MarketTier,
    pub status: RuleStatus,
    /// 进入 Top5 的目标月销量 = 第 5 名月销量 × 1.05
    pub target_monthly_units: Decimal,
    pub scenarios: Scenarios,
}

pub fn market_tier(
    input: &MarketInput,
    params: &ParamSnapshot,
) -> Result<Calculation<MarketResult>, CoreError> {
    non_negative("top100_monthly_units", input.top100_monthly_units)?;
    non_negative("rank5_monthly_units", input.rank5_monthly_units)?;
    let mut lines = Vec::new();

    let mut tier_refs = Vec::new();
    let mid_large_min = rule_number(params, "market_mid_large_min_units", &mut tier_refs)?;
    let small_min = rule_number(params, "market_small_min_units", &mut tier_refs)?;
    let units = input.top100_monthly_units;
    let (tier, status) = if units >= mid_large_min {
        (MarketTier::MidLarge, RuleStatus::Exclude)
    } else if units >= small_min {
        (MarketTier::Small, RuleStatus::Pass)
    } else {
        (MarketTier::Micro, RuleStatus::Pass)
    };
    lines.push(line("Top100 月销量", units, "件", tier_refs));

    let mut target_refs = Vec::new();
    let target_factor = rule_number(params, "top5_target_factor", &mut target_refs)?;
    let target = input.rank5_monthly_units * target_factor;
    lines.push(line(
        "目标月销量（第 5 名 × 系数）",
        target,
        "件",
        target_refs.clone(),
    ));

    let mut conservative_refs = Vec::new();
    let conservative_factor = rule_number(
        params,
        "scenario_conservative_factor",
        &mut conservative_refs,
    )?;
    let conservative = input.rank5_monthly_units * conservative_factor;
    lines.push(line(
        "保守情景月销量",
        conservative,
        "件",
        conservative_refs,
    ));
    lines.push(line("目标情景月销量", target, "件", target_refs));
    let mut upside_refs = Vec::new();
    let upside_factor = rule_number(params, "scenario_upside_factor", &mut upside_refs)?;
    let upside = input.rank5_monthly_units * upside_factor;
    lines.push(line("上行情景月销量", upside, "件", upside_refs));

    Ok(Calculation {
        result: MarketResult {
            tier,
            status,
            target_monthly_units: target,
            scenarios: Scenarios {
                conservative,
                target,
                upside,
            },
        },
        breakdown: Breakdown {
            as_of: params.as_of(),
            lines,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::tests::{d, snapshot};

    fn tier(units: &str) -> (MarketTier, RuleStatus) {
        let input = MarketInput {
            top100_monthly_units: d(units),
            rank5_monthly_units: d("1000"),
        };
        let result = market_tier(&input, &snapshot()).unwrap().result;
        (result.tier, result.status)
    }

    #[test]
    fn tier_boundaries() {
        assert_eq!(tier("100000"), (MarketTier::MidLarge, RuleStatus::Exclude));
        assert_eq!(tier("99999"), (MarketTier::Small, RuleStatus::Pass));
        assert_eq!(tier("30000"), (MarketTier::Small, RuleStatus::Pass));
        assert_eq!(tier("29999"), (MarketTier::Micro, RuleStatus::Pass));
        assert_eq!(tier("0"), (MarketTier::Micro, RuleStatus::Pass));
    }

    #[test]
    fn target_and_scenarios_from_rank5() {
        let input = MarketInput {
            top100_monthly_units: d("50000"),
            rank5_monthly_units: d("2000"),
        };
        let calc = market_tier(&input, &snapshot()).unwrap();
        assert_eq!(calc.result.target_monthly_units, d("2100"));
        assert_eq!(
            calc.result.scenarios,
            Scenarios {
                conservative: d("1400"),
                target: d("2100"),
                upside: d("2600"),
            }
        );
        let target_line = &calc.breakdown.lines[1];
        assert_eq!(target_line.params[0].key.key, "top5_target_factor");
    }

    #[test]
    fn rejects_negative_units() {
        let input = MarketInput {
            top100_monthly_units: d("-1"),
            rank5_monthly_units: d("0"),
        };
        assert!(matches!(
            market_tier(&input, &snapshot()),
            Err(CoreError::InvalidInput { .. })
        ));
    }
}
