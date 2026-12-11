//! 亚马逊运营模块的平台核心（技术方案第 4 节）。
//!
//! 纯计算，不做 IO、不调用 AI。后续所有计算共用这里的约定：
//!
//! - 金额用 [`Money`]（`rust_decimal` 定点小数 + 币种），不用浮点。
//! - 尺寸重量内部统一 cm / g，换算常量集中在 [`units`]。
//! - 费率和阈值都是带生效期的 [`ParamRecord`]，计算前由服务层按日期取出 [`ParamSnapshot`]。
//! - 计算函数统一为 `calc(输入, &ParamSnapshot) -> Result<Calculation<结果>, CoreError>`，
//!   [`Calculation::breakdown`] 列出每个数字用了哪条参数的哪个版本。

mod calc;
mod error;
mod money;
mod params;
pub mod selection;
pub mod units;

pub use calc::{Breakdown, BreakdownLine, Calculation};
pub use error::CoreError;
pub use money::{convert_money, exchange_rate_key, Currency, Money, EXCHANGE_RATE_TABLE};
pub use params::{
    validate_save, ParamKey, ParamRecord, ParamRef, ParamSnapshot, ParamSource, ParamStatus,
    ParamValue,
};
pub use units::{Dimensions, FreightDivisor, Length, Weight};
