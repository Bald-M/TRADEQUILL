//! 只追加的审计日志。

use rusqlite::{params, Connection, Transaction};
use serde::Serialize;

use crate::{db_error, json_error, new_id, now, Actor};

pub const LIST_LIMIT: u32 = 200;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub id: String,
    pub at: String,
    pub actor: String,
    pub action: String,
    pub entity: String,
    pub entity_id: String,
    pub entity_version: i64,
    pub detail: Option<serde_json::Value>,
}

fn append(
    tx: &Transaction<'_>,
    actor: &Actor,
    action: &str,
    (entity, entity_id, entity_version): (&str, &str, i64),
    detail: Option<String>,
) -> Result<(), String> {
    tx.execute(
        "INSERT INTO ops_audit_log
            (id, action, entity, entity_id, entity_version, detail, updated_by, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            new_id(),
            action,
            entity,
            entity_id,
            entity_version,
            detail,
            actor.to_string(),
            now()
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

pub(crate) fn created(
    tx: &Transaction<'_>,
    actor: &Actor,
    entity: &str,
    id: &str,
    version: i64,
) -> Result<(), String> {
    append(tx, actor, "create", (entity, id, version), None)
}

/// 覆盖写入前后的内容都进日志，旧值不会丢。
pub(crate) fn updated<T: Serialize>(
    tx: &Transaction<'_>,
    actor: &Actor,
    (entity, id, version): (&str, &str, i64),
    before: &T,
    after: &T,
) -> Result<(), String> {
    let detail = serde_json::to_string(&serde_json::json!({ "before": before, "after": after }))
        .map_err(json_error)?;
    append(tx, actor, "update", (entity, id, version), Some(detail))
}

/// 最近的审计记录，新的在前。
pub fn list(conn: &Connection) -> Result<Vec<AuditEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, updated_at, updated_by, action, entity, entity_id, entity_version, detail
             FROM ops_audit_log ORDER BY rowid DESC LIMIT ?1",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map([LIST_LIMIT], |r| {
            Ok((
                AuditEntry {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    actor: r.get(2)?,
                    action: r.get(3)?,
                    entity: r.get(4)?,
                    entity_id: r.get(5)?,
                    entity_version: r.get(6)?,
                    detail: None,
                },
                r.get::<_, Option<String>>(7)?,
            ))
        })
        .map_err(db_error)?;
    rows.map(|row| {
        let (mut entry, detail) = row.map_err(db_error)?;
        entry.detail = detail
            .map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(json_error)?;
        Ok(entry)
    })
    .collect()
}
