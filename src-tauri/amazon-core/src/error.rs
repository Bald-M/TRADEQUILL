use std::fmt;

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::money::Currency;
use crate::params::{ParamKey, ParamRef};

/// 核心层的全部错误。缺失、过期参数都返回明确错误，不静默用旧值。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    /// 两个金额币种不同，不能直接相加减。
    CurrencyMismatch { left: Currency, right: Currency },
    /// 生效开始日不早于结束日。
    InvalidInterval {
        key: ParamKey,
        effective_from: NaiveDate,
        effective_to: NaiveDate,
    },
    /// 同一键的生效区间与另一条参数重叠。
    OverlappingInterval {
        key: ParamKey,
        existing: Box<ParamRef>,
    },
    /// 版本号不是在最新版本上加一（新参数从 1 开始）。
    VersionConflict {
        key: ParamKey,
        id: String,
        expected: u32,
        actual: u32,
    },
    /// 同一参数 id 的新版本改了表名或键。
    KeyChanged {
        id: String,
        from: ParamKey,
        to: ParamKey,
    },
    /// 计算日期没有任何已生效参数。
    MissingParam { key: ParamKey, as_of: NaiveDate },
    /// 多条已生效参数同时覆盖计算日期。
    ConflictingParams {
        key: ParamKey,
        as_of: NaiveDate,
        conflicting: Vec<ParamRef>,
    },
    /// 已生效参数在计算日期前已经结束。
    ExpiredParam {
        key: ParamKey,
        as_of: NaiveDate,
        ended: NaiveDate,
    },
    /// 已生效参数在计算日期之后才开始。
    NotYetEffective {
        key: ParamKey,
        as_of: NaiveDate,
        starts: NaiveDate,
    },
    /// 参数值的类型或取值不符合计算要求。
    InvalidParamValue { key: ParamKey, reason: String },
    /// 头程体积重除数必须为正。
    InvalidFreightDivisor(Decimal),
    /// 计算输入不合法，如分母为零、负销量、未知风险代码。
    InvalidInput { field: String, reason: String },
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CurrencyMismatch { left, right } => {
                write!(f, "币种不同不能直接运算：{left} 与 {right}")
            }
            Self::InvalidInterval {
                key,
                effective_from,
                effective_to,
            } => write!(
                f,
                "参数 {key} 的生效开始日 {effective_from} 必须早于结束日 {effective_to}"
            ),
            Self::OverlappingInterval { key, existing } => write!(
                f,
                "参数 {key} 的生效区间与 {} 第 {} 版重叠",
                existing.id, existing.version
            ),
            Self::VersionConflict {
                key,
                id,
                expected,
                actual,
            } => write!(
                f,
                "参数 {key}（{id}）版本号应为 {expected}，实际为 {actual}"
            ),
            Self::KeyChanged { id, from, to } => {
                write!(f, "参数 {id} 的新版本不能把键 {from} 改成 {to}")
            }
            Self::MissingParam { key, as_of } => {
                write!(f, "{as_of} 没有已生效的参数 {key}")
            }
            Self::ConflictingParams {
                key,
                as_of,
                conflicting,
            } => {
                let ids: Vec<String> = conflicting
                    .iter()
                    .map(|r| format!("{} 第 {} 版", r.id, r.version))
                    .collect();
                write!(
                    f,
                    "{as_of} 参数 {key} 有多条已生效版本同时覆盖：{}",
                    ids.join("、")
                )
            }
            Self::ExpiredParam { key, as_of, ended } => {
                write!(f, "参数 {key} 已于 {ended} 结束，{as_of} 没有可用版本")
            }
            Self::NotYetEffective { key, as_of, starts } => {
                write!(f, "参数 {key} 自 {starts} 起生效，{as_of} 尚未生效")
            }
            Self::InvalidParamValue { key, reason } => {
                write!(f, "参数 {key} 的值无效：{reason}")
            }
            Self::InvalidFreightDivisor(divisor) => {
                write!(f, "头程体积重除数必须为正，实际为 {divisor}")
            }
            Self::InvalidInput { field, reason } => write!(f, "输入 {field} 无效：{reason}"),
        }
    }
}

impl std::error::Error for CoreError {}
