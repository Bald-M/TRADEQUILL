use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::params::ParamRef;

/// 一次计算的结果和明细：`calc(输入, &ParamSnapshot) -> Result<Calculation<T>, CoreError>`。
#[derive(Debug, Clone, PartialEq)]
pub struct Calculation<T> {
    pub result: T,
    pub breakdown: Breakdown,
}

/// 计算明细：参数快照的日期，以及每个数字的来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Breakdown {
    pub as_of: NaiveDate,
    pub lines: Vec<BreakdownLine>,
}

/// 明细中的一个数字，`params` 列出它用了哪条参数的哪个版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakdownLine {
    pub item: String,
    pub value: Decimal,
    pub unit: String,
    pub params: Vec<ParamRef>,
}
