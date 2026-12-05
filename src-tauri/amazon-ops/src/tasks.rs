//! 任务与运行记录。看板状态的流转规则由 #66 定义，这里只保存。

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{audit, db_error, expect_current, json_error, new_id, now, required, write, Actor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Module {
    Selection,
    Cost,
    Competitor,
    Replenishment,
}

impl Module {
    fn as_str(self) -> &'static str {
        match self {
            Self::Selection => "selection",
            Self::Cost => "cost",
            Self::Competitor => "competitor",
            Self::Replenishment => "replenishment",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "cost" => Self::Cost,
            "competitor" => Self::Competitor,
            "replenishment" => Self::Replenishment,
            _ => Self::Selection,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    pub module: Module,
    pub title: String,
    /// 类目节点、关键词或竞品 ASIN 等任务参数。
    pub input: Value,
    pub status: String,
    pub assignee: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskUpdate {
    pub id: String,
    /// 读取时的版本。
    pub version: i64,
    pub title: String,
    pub status: String,
    pub assignee: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub module: Module,
    pub title: String,
    pub input: Value,
    pub status: String,
    pub assignee: Option<String>,
    pub version: i64,
    pub updated_by: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRun {
    pub id: String,
    pub task_id: String,
    pub runner: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub outcome: String,
    pub quota_used: i64,
    pub error: Option<String>,
    pub version: i64,
}

const TASK_COLUMNS: &str =
    "id, module, title, input, status, assignee, version, updated_by, updated_at";
const RUN_COLUMNS: &str =
    "id, task_id, runner, started_at, ended_at, outcome, quota_used, error, version";

fn task_row(r: &Row<'_>) -> rusqlite::Result<(Task, String)> {
    Ok((
        Task {
            id: r.get(0)?,
            module: Module::parse(&r.get::<_, String>(1)?),
            title: r.get(2)?,
            input: Value::Null,
            status: r.get(4)?,
            assignee: r.get(5)?,
            version: r.get(6)?,
            updated_by: r.get(7)?,
            updated_at: r.get(8)?,
        },
        r.get(3)?,
    ))
}

fn with_input((mut task, input): (Task, String)) -> Result<Task, String> {
    task.input = serde_json::from_str(&input).map_err(json_error)?;
    Ok(task)
}

fn run_row(r: &Row<'_>) -> rusqlite::Result<TaskRun> {
    Ok(TaskRun {
        id: r.get(0)?,
        task_id: r.get(1)?,
        runner: r.get(2)?,
        started_at: r.get(3)?,
        ended_at: r.get(4)?,
        outcome: r.get(5)?,
        quota_used: r.get(6)?,
        error: r.get(7)?,
        version: r.get(8)?,
    })
}

pub fn get(conn: &Connection, id: &str) -> Result<Task, String> {
    conn.query_row(
        &format!("SELECT {TASK_COLUMNS} FROM ops_tasks WHERE id = ?1 AND deleted = 0"),
        [id],
        task_row,
    )
    .optional()
    .map_err(db_error)?
    .ok_or_else(|| "找不到该任务。".to_string())
    .and_then(with_input)
}

pub fn list(conn: &Connection) -> Result<Vec<Task>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {TASK_COLUMNS} FROM ops_tasks WHERE deleted = 0 ORDER BY id"
        ))
        .map_err(db_error)?;
    let rows = stmt.query_map([], task_row).map_err(db_error)?;
    rows.map(|row| with_input(row.map_err(db_error)?)).collect()
}

fn assignee(value: Option<String>) -> Option<String> {
    value
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

pub fn create(conn: &mut Connection, actor: &Actor, input: NewTask) -> Result<Task, String> {
    let id = new_id();
    write(conn, |tx| {
        tx.execute(
            "INSERT INTO ops_tasks
                (id, module, title, input, status, assignee, updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                input.module.as_str(),
                required(&input.title, "任务标题")?,
                input.input.to_string(),
                required(&input.status, "任务状态")?,
                assignee(input.assignee),
                actor.to_string(),
                now()
            ],
        )
        .map_err(db_error)?;
        audit::created(tx, actor, "ops_tasks", &id, 1)?;
        get(tx, &id)
    })
}

pub fn update(conn: &mut Connection, actor: &Actor, input: TaskUpdate) -> Result<Task, String> {
    write(conn, |tx| {
        let before = get(tx, &input.id)?;
        let changed = tx
            .execute(
                "UPDATE ops_tasks SET title = ?3, status = ?4, assignee = ?5,
                    version = version + 1, updated_by = ?6, updated_at = ?7
                 WHERE id = ?1 AND version = ?2 AND deleted = 0",
                params![
                    input.id,
                    input.version,
                    required(&input.title, "任务标题")?,
                    required(&input.status, "任务状态")?,
                    assignee(input.assignee),
                    actor.to_string(),
                    now()
                ],
            )
            .map_err(db_error)?;
        expect_current(changed)?;
        let after = get(tx, &input.id)?;
        let entity = ("ops_tasks", after.id.as_str(), after.version);
        audit::updated(tx, actor, entity, &before, &after)?;
        Ok(after)
    })
}

fn get_run(conn: &Connection, id: &str) -> Result<TaskRun, String> {
    conn.query_row(
        &format!("SELECT {RUN_COLUMNS} FROM ops_task_runs WHERE id = ?1 AND deleted = 0"),
        [id],
        run_row,
    )
    .optional()
    .map_err(db_error)?
    .ok_or_else(|| "找不到该运行记录。".to_string())
}

pub fn list_runs(conn: &Connection, task_id: &str) -> Result<Vec<TaskRun>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM ops_task_runs
             WHERE task_id = ?1 AND deleted = 0 ORDER BY id"
        ))
        .map_err(db_error)?;
    let rows = stmt.query_map([task_id], run_row).map_err(db_error)?;
    rows.collect::<Result<_, _>>().map_err(db_error)
}

/// 领取互斥与租约由 #71 在服务器上实现，这里只记录一次运行。
pub fn start_run(conn: &mut Connection, actor: &Actor, task_id: &str) -> Result<TaskRun, String> {
    let id = new_id();
    write(conn, |tx| {
        tx.execute(
            "INSERT INTO ops_task_runs
                (id, task_id, runner, started_at, outcome, updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'running', ?3, ?4)",
            params![id, task_id, actor.to_string(), now()],
        )
        .map_err(db_error)?;
        audit::created(tx, actor, "ops_task_runs", &id, 1)?;
        get_run(tx, &id)
    })
}

/// 结束一次运行；`error` 有值表示失败。消耗次数按本次运行期间的证据由调用方汇总。
pub fn finish_run(
    conn: &mut Connection,
    actor: &Actor,
    id: &str,
    quota_used: u32,
    error: Option<String>,
) -> Result<TaskRun, String> {
    write(conn, |tx| {
        let before = get_run(tx, id)?;
        let changed = tx
            .execute(
                "UPDATE ops_task_runs SET ended_at = ?2, quota_used = ?3, error = ?4,
                    outcome = CASE WHEN ?4 IS NULL THEN 'succeeded' ELSE 'failed' END,
                    version = version + 1, updated_by = ?5, updated_at = ?2
                 WHERE id = ?1 AND outcome = 'running' AND deleted = 0",
                params![id, now(), quota_used, error, actor.to_string()],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("该运行已经结束。".into());
        }
        let after = get_run(tx, id)?;
        audit::updated(
            tx,
            actor,
            ("ops_task_runs", id, after.version),
            &before,
            &after,
        )?;
        Ok(after)
    })
}
