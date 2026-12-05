//! 待处理建议：Agent 或平台提出，只能由人决定。回看结果由 #72 写入。

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{audit, db_error, expect_current, json_error, new_id, now, required, write, Actor};

/// 依据至少包含一条证据或计算记录。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Basis {
    pub evidence: Vec<String>,
    pub calculations: Vec<String>,
}

pub struct NewSuggestion {
    pub task_id: Option<String>,
    pub kind: String,
    pub params: Value,
    pub basis: Basis,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Decision {
    Accept,
    Modify { params: Value },
    Reject,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionInput {
    pub id: String,
    /// 读取时的版本。
    pub version: i64,
    pub decision: Decision,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: String,
    pub task_id: Option<String>,
    pub kind: String,
    pub params: Value,
    pub basis: Basis,
    pub status: String,
    pub final_params: Option<Value>,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub reason: Option<String>,
    pub review_7d: Option<String>,
    pub review_14d: Option<String>,
    pub version: i64,
    pub updated_by: String,
    pub updated_at: String,
}

const COLUMNS: &str = "id, task_id, kind, params, basis, status, final_params, decided_by,
    decided_at, reason, review_7d, review_14d, version, updated_by, updated_at";

fn parse(r: &Row<'_>) -> rusqlite::Result<Result<Suggestion, String>> {
    let params: String = r.get(3)?;
    let basis: String = r.get(4)?;
    let final_params: Option<String> = r.get(6)?;
    let mut suggestion = Suggestion {
        id: r.get(0)?,
        task_id: r.get(1)?,
        kind: r.get(2)?,
        params: Value::Null,
        basis: Basis::default(),
        status: r.get(5)?,
        final_params: None,
        decided_by: r.get(7)?,
        decided_at: r.get(8)?,
        reason: r.get(9)?,
        review_7d: r.get(10)?,
        review_14d: r.get(11)?,
        version: r.get(12)?,
        updated_by: r.get(13)?,
        updated_at: r.get(14)?,
    };
    let fill = || -> Result<Suggestion, serde_json::Error> {
        suggestion.params = serde_json::from_str(&params)?;
        suggestion.basis = serde_json::from_str(&basis)?;
        suggestion.final_params = final_params
            .map(|text| serde_json::from_str(&text))
            .transpose()?;
        Ok(suggestion)
    };
    Ok((fill)().map_err(json_error))
}

pub fn get(conn: &Connection, id: &str) -> Result<Suggestion, String> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM ops_suggestions WHERE id = ?1 AND deleted = 0"),
        [id],
        parse,
    )
    .optional()
    .map_err(db_error)?
    .ok_or_else(|| "找不到该建议。".to_string())?
}

pub fn list(conn: &Connection) -> Result<Vec<Suggestion>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM ops_suggestions WHERE deleted = 0 ORDER BY id"
        ))
        .map_err(db_error)?;
    let rows = stmt.query_map([], parse).map_err(db_error)?;
    rows.map(|row| row.map_err(db_error)?).collect()
}

pub fn create(
    conn: &mut Connection,
    actor: &Actor,
    input: NewSuggestion,
) -> Result<Suggestion, String> {
    if input.basis.evidence.is_empty() && input.basis.calculations.is_empty() {
        return Err("建议必须引用证据或计算记录。".into());
    }
    let id = new_id();
    write(conn, |tx| {
        for (table, ids) in [
            ("ops_evidence", &input.basis.evidence),
            ("ops_calculations", &input.basis.calculations),
        ] {
            for basis_id in ids {
                let found: bool = tx
                    .query_row(
                        &format!(
                            "SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1 AND deleted = 0)"
                        ),
                        [basis_id],
                        |r| r.get(0),
                    )
                    .map_err(db_error)?;
                if !found {
                    return Err("建议引用的证据或计算记录不存在。".into());
                }
            }
        }
        tx.execute(
            "INSERT INTO ops_suggestions
                (id, task_id, kind, params, basis, status, updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6, ?7)",
            params![
                id,
                input.task_id,
                required(&input.kind, "建议类型")?,
                input.params.to_string(),
                serde_json::to_string(&input.basis).map_err(json_error)?,
                actor.to_string(),
                now()
            ],
        )
        .map_err(db_error)?;
        audit::created(tx, actor, "ops_suggestions", &id, 1)?;
        get(tx, &id)
    })
}

/// 采纳、修改后采纳或驳回，必须由人写明理由；已决定的不能再改。
pub fn decide(
    conn: &mut Connection,
    actor: &Actor,
    input: DecisionInput,
) -> Result<Suggestion, String> {
    actor.require_human("处理建议")?;
    let reason = required(&input.reason, "理由")?;
    let (status, final_params) = match input.decision {
        Decision::Accept => ("accepted", None),
        Decision::Modify { params } => ("modified", Some(params.to_string())),
        Decision::Reject => ("rejected", None),
    };
    write(conn, |tx| {
        let before = get(tx, &input.id)?;
        let changed = tx
            .execute(
                "UPDATE ops_suggestions SET status = ?3, final_params = ?4, decided_by = ?5,
                    decided_at = ?6, reason = ?7, version = version + 1, updated_by = ?5,
                    updated_at = ?6
                 WHERE id = ?1 AND version = ?2 AND status = 'pending' AND deleted = 0",
                params![
                    input.id,
                    input.version,
                    status,
                    final_params,
                    actor.to_string(),
                    now(),
                    reason
                ],
            )
            .map_err(db_error)?;
        expect_current(changed)?;
        let after = get(tx, &input.id)?;
        let entity = ("ops_suggestions", after.id.as_str(), after.version);
        audit::updated(tx, actor, entity, &before, &after)?;
        Ok(after)
    })
}
