//! 亚马逊运营模块的本机存储（技术方案第 5.1 节，#62）。
//!
//! - 主键为 UUIDv7；每行带 `version`、`updated_by`、`updated_at`、`deleted`。
//! - 每次写入都在同一事务里追加一条审计，写入失败则审计一并回滚。
//! - 只读写 `ops_` 表，不引用客户、询盘、报价等个人业务表。
//!
//! 数据库由应用的存储层打开（外键已启用）并在迁移事务里调用 [`migrate`]。

pub mod audit;
pub mod candidates;
pub mod evidence;
pub mod params;
pub mod suggestions;
pub mod tasks;

use std::fmt;

use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};

/// 写操作的发起者，存入 `updated_by` 并进审计日志。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Human(String),
    Agent(String),
    /// 平台自身的定时任务。
    Platform,
}

impl Actor {
    /// #71 团队登录之前，本机操作人没有账号。
    pub fn local_human() -> Self {
        Self::Human("local".into())
    }

    fn require_human(&self, action: &str) -> Result<(), String> {
        match self {
            Self::Human(_) => Ok(()),
            _ => Err(format!("{action}需要人确认。")),
        }
    }
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Human(id) => write!(f, "human:{id}"),
            Self::Agent(id) => write!(f, "agent:{id}"),
            Self::Platform => f.write_str("platform"),
        }
    }
}

/// schema 12。由调用方的迁移事务执行。
pub fn migrate(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction.execute_batch(include_str!("schema.sql"))
}

/// schema 16：选品任务看板的挂起与指定 Agent（#66）。在 [`migrate`] 之后执行。
pub fn migrate_board(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction.execute_batch(include_str!("board.sql"))
}

fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn db_error(error: rusqlite::Error) -> String {
    match error.sqlite_error_code() {
        Some(ErrorCode::ConstraintViolation) => "关联的记录不存在，或内容不符合要求。".into(),
        _ => "运营数据操作失败，请重试。".into(),
    }
}

fn json_error(_: serde_json::Error) -> String {
    "运营数据格式无效。".into()
}

fn write<T>(
    conn: &mut Connection,
    operation: impl FnOnce(&Transaction<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let value = operation(&tx)?;
    tx.commit().map_err(db_error)?;
    Ok(value)
}

fn required(value: &str, label: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(format!("请填写{label}。"));
    }
    Ok(value.to_string())
}

/// 乐观锁：没有更新到任何行说明版本已变。
fn expect_current(changed: usize) -> Result<(), String> {
    if changed == 1 {
        Ok(())
    } else {
        Err("记录不存在或已被更新，请刷新后重试。".into())
    }
}

#[cfg(test)]
mod tests;
