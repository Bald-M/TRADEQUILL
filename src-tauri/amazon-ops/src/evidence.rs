//! 数据源调用证据与用量账本。

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{audit, db_error, json_error, new_id, now, required, write, Actor};

pub struct NewEvidence {
    pub task_id: Option<String>,
    pub source: String,
    pub tool: String,
    pub arguments: Value,
    /// 数据源返回的原文，原样保存。
    pub response: String,
    pub device: String,
    pub quota_used: u32,
}

/// 没有产生新证据的调用：命中缓存，或调用失败但已扣次数。
pub struct NewUsage {
    pub task_id: Option<String>,
    pub evidence_id: Option<String>,
    pub source: String,
    pub tool: String,
    pub quota_used: u32,
    pub cached: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub id: String,
    pub task_id: Option<String>,
    pub source: String,
    pub tool: String,
    pub arguments: Value,
    pub response: String,
    pub response_hash: String,
    pub fetched_at: String,
    pub device: String,
    pub requested_by: String,
    pub quota_used: i64,
}

/// 保存一次真实调用的证据，并在同一事务里记账。
pub fn record(conn: &mut Connection, actor: &Actor, input: NewEvidence) -> Result<String, String> {
    let id = new_id();
    let at = now();
    let hash = format!("{:x}", Sha256::digest(input.response.as_bytes()));
    write(conn, |tx| {
        tx.execute(
            "INSERT INTO ops_evidence
                (id, task_id, source, tool, arguments, response, response_hash, fetched_at,
                 device, requested_by, quota_used, updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?10, ?8)",
            params![
                id,
                input.task_id,
                required(&input.source, "数据源")?,
                required(&input.tool, "工具名")?,
                input.arguments.to_string(),
                input.response,
                hash,
                at,
                required(&input.device, "电脑")?,
                actor.to_string(),
                input.quota_used
            ],
        )
        .map_err(db_error)?;
        audit::created(tx, actor, "ops_evidence", &id, 1)?;
        insert_usage(
            tx,
            actor,
            NewUsage {
                task_id: input.task_id,
                evidence_id: Some(id.clone()),
                source: input.source,
                tool: input.tool,
                quota_used: input.quota_used,
                cached: false,
            },
        )?;
        Ok(id.clone())
    })
}

pub fn record_usage(
    conn: &mut Connection,
    actor: &Actor,
    input: NewUsage,
) -> Result<String, String> {
    write(conn, |tx| insert_usage(tx, actor, input))
}

fn insert_usage(tx: &Transaction<'_>, actor: &Actor, input: NewUsage) -> Result<String, String> {
    let id = new_id();
    tx.execute(
        "INSERT INTO ops_usage
            (id, task_id, evidence_id, source, tool, used_by, quota_used, cached,
             updated_by, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?6, ?9)",
        params![
            id,
            input.task_id,
            input.evidence_id,
            required(&input.source, "数据源")?,
            required(&input.tool, "工具名")?,
            actor.to_string(),
            input.quota_used,
            input.cached,
            now()
        ],
    )
    .map_err(db_error)?;
    audit::created(tx, actor, "ops_usage", &id, 1)?;
    Ok(id)
}

pub fn get(conn: &Connection, id: &str) -> Result<Evidence, String> {
    let (mut evidence, arguments) = conn
        .query_row(
            "SELECT id, task_id, source, tool, arguments, response, response_hash, fetched_at,
                device, requested_by, quota_used
             FROM ops_evidence WHERE id = ?1 AND deleted = 0",
            [id],
            |r| {
                Ok((
                    Evidence {
                        id: r.get(0)?,
                        task_id: r.get(1)?,
                        source: r.get(2)?,
                        tool: r.get(3)?,
                        arguments: Value::Null,
                        response: r.get(5)?,
                        response_hash: r.get(6)?,
                        fetched_at: r.get(7)?,
                        device: r.get(8)?,
                        requested_by: r.get(9)?,
                        quota_used: r.get(10)?,
                    },
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?
        .ok_or_else(|| "找不到该证据。".to_string())?;
    evidence.arguments = serde_json::from_str(&arguments).map_err(json_error)?;
    Ok(evidence)
}
