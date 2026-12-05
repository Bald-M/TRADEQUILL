//! 候选产品与指标值。

use rusqlite::{params, Connection, OptionalExtension, Row};
use rust_decimal::Decimal;
use serde::Serialize;

use crate::{audit, db_error, new_id, now, required, write, Actor};

pub struct NewCandidate {
    pub task_id: String,
    pub marketplace: String,
    pub asin: String,
    pub title: String,
}

/// 指标的出处：平台从证据里解析，或由平台计算。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Provenance {
    Evidence(String),
    Calculation(String),
}

pub struct MetricInput {
    pub candidate_id: String,
    pub name: String,
    pub value: Decimal,
    pub unit: String,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metric {
    pub id: String,
    pub name: String,
    /// 十进制文本，不经过浮点。
    pub value: String,
    pub unit: String,
    pub evidence_id: Option<String>,
    pub calculation_id: Option<String>,
    pub version: i64,
    pub updated_by: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    pub task_id: String,
    pub marketplace: String,
    pub asin: String,
    pub title: String,
    pub version: i64,
    pub updated_by: String,
    pub updated_at: String,
    pub metrics: Vec<Metric>,
}

const METRIC_COLUMNS: &str =
    "id, name, value, unit, evidence_id, calculation_id, version, updated_by, updated_at";

fn metric_row(r: &Row<'_>) -> rusqlite::Result<Metric> {
    Ok(Metric {
        id: r.get(0)?,
        name: r.get(1)?,
        value: r.get(2)?,
        unit: r.get(3)?,
        evidence_id: r.get(4)?,
        calculation_id: r.get(5)?,
        version: r.get(6)?,
        updated_by: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

pub fn create(conn: &mut Connection, actor: &Actor, input: NewCandidate) -> Result<String, String> {
    let id = new_id();
    write(conn, |tx| {
        tx.execute(
            "INSERT INTO ops_candidates
                (id, task_id, marketplace, asin, title, updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                input.task_id,
                required(&input.marketplace, "站点")?,
                required(&input.asin, "ASIN")?,
                required(&input.title, "品名")?,
                actor.to_string(),
                now()
            ],
        )
        .map_err(db_error)?;
        audit::created(tx, actor, "ops_candidates", &id, 1)?;
        Ok(id.clone())
    })
}

pub fn list(conn: &Connection, task_id: &str) -> Result<Vec<Candidate>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, task_id, marketplace, asin, title, version, updated_by, updated_at
             FROM ops_candidates WHERE task_id = ?1 AND deleted = 0 ORDER BY id",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map([task_id], |r| {
            Ok(Candidate {
                id: r.get(0)?,
                task_id: r.get(1)?,
                marketplace: r.get(2)?,
                asin: r.get(3)?,
                title: r.get(4)?,
                version: r.get(5)?,
                updated_by: r.get(6)?,
                updated_at: r.get(7)?,
                metrics: Vec::new(),
            })
        })
        .map_err(db_error)?;
    rows.map(|row| {
        let mut candidate = row.map_err(db_error)?;
        candidate.metrics = metrics(conn, &candidate.id)?;
        Ok(candidate)
    })
    .collect()
}

fn metrics(conn: &Connection, candidate_id: &str) -> Result<Vec<Metric>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {METRIC_COLUMNS} FROM ops_metrics
             WHERE candidate_id = ?1 AND deleted = 0 ORDER BY name"
        ))
        .map_err(db_error)?;
    let rows = stmt
        .query_map([candidate_id], metric_row)
        .map_err(db_error)?;
    rows.collect::<Result<_, _>>().map_err(db_error)
}

/// 写入或更新一个指标；旧值与旧出处保留在审计日志里。
pub fn set_metric(
    conn: &mut Connection,
    actor: &Actor,
    input: MetricInput,
) -> Result<Metric, String> {
    let name = required(&input.name, "指标名")?;
    let (evidence_id, calculation_id) = match &input.provenance {
        Provenance::Evidence(id) => (Some(id), None),
        Provenance::Calculation(id) => (None, Some(id)),
    };
    write(conn, |tx| {
        let read = || {
            tx.query_row(
                &format!(
                    "SELECT {METRIC_COLUMNS} FROM ops_metrics
                     WHERE candidate_id = ?1 AND name = ?2 AND deleted = 0"
                ),
                params![input.candidate_id, name],
                metric_row,
            )
            .optional()
            .map_err(db_error)
        };
        let before = read()?;
        tx.execute(
            "INSERT INTO ops_metrics
                (id, candidate_id, name, value, unit, evidence_id, calculation_id,
                 updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (candidate_id, name) DO UPDATE SET
                value = excluded.value, unit = excluded.unit,
                evidence_id = excluded.evidence_id, calculation_id = excluded.calculation_id,
                version = version + 1, updated_by = excluded.updated_by,
                updated_at = excluded.updated_at, deleted = 0",
            params![
                new_id(),
                input.candidate_id,
                name,
                input.value.to_string(),
                input.unit.trim(),
                evidence_id,
                calculation_id,
                actor.to_string(),
                now()
            ],
        )
        .map_err(db_error)?;
        let after = read()?.ok_or("运营数据操作失败，请重试。")?;
        match before {
            None => audit::created(tx, actor, "ops_metrics", &after.id, after.version)?,
            Some(before) => {
                let entity = ("ops_metrics", after.id.as_str(), after.version);
                audit::updated(tx, actor, entity, &before, &after)?;
            }
        }
        Ok(after)
    })
}
