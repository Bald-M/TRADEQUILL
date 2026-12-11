//! 6.4 风险排除 P0–P3。风险代码属于哪一级由参数 `risk_levels` 决定。

use std::collections::BTreeMap;

use super::{invalid, rule_key, RuleStatus};
use crate::calc::{Breakdown, BreakdownLine, Calculation};
use crate::error::CoreError;
use crate::params::ParamSnapshot;
use rust_decimal::Decimal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RiskLevel {
    /// 自动排除；解禁须负责人明确决定
    P0,
    /// 自动排除；不带电的低认证配件可人工放行
    P1,
    /// 进入数据筛选前由人决定，未处理不能往下走
    P2,
    /// 只记录，综合评分时判断
    P3,
}

impl RiskLevel {
    fn code(self) -> &'static str {
        match self {
            Self::P0 => "P0",
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
        }
    }
}

/// 人对一条风险的处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskDecision {
    /// 还没人处理
    Undecided,
    /// P0/P1：负责人明确放行
    Release,
    /// 排除
    Exclude,
    /// P2：有条件继续
    ContinueWithConditions,
    /// P2：补资料
    NeedMoreInfo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiskFlag {
    pub code: String,
    pub decision: RiskDecision,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiskItemResult {
    pub code: String,
    pub level: RiskLevel,
    pub decision: RiskDecision,
    pub status: RuleStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiskResult {
    pub items: Vec<RiskItemResult>,
    pub status: RuleStatus,
}

/// 解析 `risk_levels`：`{"P0": [代码…], …}`，每个代码只能属于一个级别。
fn parse_levels(levels: &serde_json::Value) -> Result<BTreeMap<String, RiskLevel>, CoreError> {
    let bad = |reason: String| CoreError::InvalidParamValue {
        key: rule_key("risk_levels"),
        reason,
    };
    let object = levels
        .as_object()
        .ok_or_else(|| bad("需要以 P0–P3 为键的对象".into()))?;
    let mut map = BTreeMap::new();
    for level in [RiskLevel::P0, RiskLevel::P1, RiskLevel::P2, RiskLevel::P3] {
        let Some(codes) = object.get(level.code()) else {
            continue;
        };
        let codes = codes
            .as_array()
            .ok_or_else(|| bad(format!("{} 需要代码数组", level.code())))?;
        for code in codes {
            let code = code
                .as_str()
                .ok_or_else(|| bad(format!("{} 的代码必须是字符串", level.code())))?;
            if map.insert(code.to_string(), level).is_some() {
                return Err(bad(format!("风险代码 {code} 出现在多个级别")));
            }
        }
    }
    if let Some(other) = object
        .keys()
        .find(|k| !["P0", "P1", "P2", "P3"].contains(&k.as_str()))
    {
        return Err(bad(format!("未知级别 {other}")));
    }
    Ok(map)
}

fn item_status(
    level: RiskLevel,
    decision: RiskDecision,
    code: &str,
) -> Result<RuleStatus, CoreError> {
    use RiskDecision::*;
    let status = match (level, decision) {
        (RiskLevel::P0 | RiskLevel::P1, Release) => RuleStatus::Pass,
        (RiskLevel::P0 | RiskLevel::P1, Undecided | Exclude) => RuleStatus::Exclude,
        (RiskLevel::P2, Undecided | NeedMoreInfo) => RuleStatus::Pending,
        (RiskLevel::P2, ContinueWithConditions) => RuleStatus::Pass,
        (RiskLevel::P2, Exclude) => RuleStatus::Exclude,
        (RiskLevel::P3, Undecided) => RuleStatus::Pass,
        (level, decision) => {
            return Err(invalid(
                &format!("risk.{code}"),
                format!("{} 风险不能使用处理方式 {decision:?}", level.code()),
            ))
        }
    };
    Ok(status)
}

pub fn risk_screen(
    flags: &[RiskFlag],
    params: &ParamSnapshot,
) -> Result<Calculation<RiskResult>, CoreError> {
    let key = rule_key("risk_levels");
    let (levels, reference) = params.json(&key)?;
    let levels = parse_levels(levels)?;
    let mut items = Vec::new();
    let mut lines = Vec::new();
    for flag in flags {
        let level = levels.get(&flag.code).copied().ok_or_else(|| {
            invalid(
                &format!("risk.{}", flag.code),
                "参数 risk_levels 中没有该风险代码",
            )
        })?;
        let status = item_status(level, flag.decision, &flag.code)?;
        lines.push(BreakdownLine {
            item: format!("风险 {}（{}）", flag.code, level.code()),
            value: Decimal::ONE,
            unit: "项".into(),
            params: vec![reference.clone()],
        });
        items.push(RiskItemResult {
            code: flag.code.clone(),
            level,
            decision: flag.decision,
            status,
        });
    }
    let status = items
        .iter()
        .map(|item| item.status)
        .max()
        .unwrap_or(RuleStatus::Pass);
    Ok(Calculation {
        result: RiskResult { items, status },
        breakdown: Breakdown {
            as_of: params.as_of(),
            lines,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::tests::snapshot;
    use RiskDecision::*;

    fn run(flags: &[(&str, RiskDecision)]) -> Result<RiskResult, CoreError> {
        let flags: Vec<RiskFlag> = flags
            .iter()
            .map(|(code, decision)| RiskFlag {
                code: (*code).into(),
                decision: *decision,
            })
            .collect();
        risk_screen(&flags, &snapshot()).map(|c| c.result)
    }

    fn status(code: &str, decision: RiskDecision) -> RuleStatus {
        run(&[(code, decision)]).unwrap().status
    }

    #[test]
    fn p0_p1_exclude_unless_released() {
        assert_eq!(status("baby", Undecided), RuleStatus::Exclude);
        assert_eq!(status("baby", Release), RuleStatus::Pass);
        assert_eq!(status("electronics", Undecided), RuleStatus::Exclude);
        assert_eq!(status("electronics", Release), RuleStatus::Pass);
        assert_eq!(status("electronics", Exclude), RuleStatus::Exclude);
    }

    #[test]
    fn p2_blocks_until_decided() {
        assert_eq!(
            status("magnet_battery_laser", Undecided),
            RuleStatus::Pending
        );
        assert_eq!(
            status("magnet_battery_laser", NeedMoreInfo),
            RuleStatus::Pending
        );
        assert_eq!(
            status("magnet_battery_laser", ContinueWithConditions),
            RuleStatus::Pass
        );
        assert_eq!(status("magnet_battery_laser", Exclude), RuleStatus::Exclude);
    }

    #[test]
    fn p3_only_recorded() {
        let r = run(&[("high_cpc", Undecided), ("strong_seasonality", Undecided)]).unwrap();
        assert_eq!(r.status, RuleStatus::Pass);
        assert!(r.items.iter().all(|i| i.level == RiskLevel::P3));
    }

    #[test]
    fn worst_item_wins_and_empty_passes() {
        assert_eq!(run(&[]).unwrap().status, RuleStatus::Pass);
        let r = run(&[
            ("high_cpc", Undecided),
            ("ppe", Undecided),
            ("grocery", Undecided),
        ])
        .unwrap();
        assert_eq!(r.status, RuleStatus::Exclude);
    }

    #[test]
    fn rejects_malformed_risk_levels() {
        use crate::params::ParamValue;
        use crate::selection::tests::snapshot_with;
        let flags = [RiskFlag {
            code: "baby".into(),
            decision: Undecided,
        }];
        for bad in [
            serde_json::json!(["baby"]),
            serde_json::json!({ "P0": ["baby"], "P2": ["baby"] }),
            serde_json::json!({ "P5": ["baby"] }),
        ] {
            let params = snapshot_with("risk_levels", ParamValue::Json(bad));
            assert!(matches!(
                risk_screen(&flags, &params),
                Err(CoreError::InvalidParamValue { .. })
            ));
        }
    }

    #[test]
    fn rejects_unknown_code_and_wrong_decision() {
        assert!(run(&[("unknown", Undecided)]).is_err());
        assert!(run(&[("baby", ContinueWithConditions)]).is_err());
        assert!(run(&[("ppe", Release)]).is_err());
        assert!(run(&[("high_cpc", Exclude)]).is_err());
    }
}
