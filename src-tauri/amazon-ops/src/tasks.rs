//! 任务、看板状态流转（#66）与运行记录。

use amazon_core::{ParamKey, ParamSnapshot};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    audit, db_error, expect_current, json_error, new_id, now, params, required, write, Actor,
};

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

/// 选品看板的状态列（需求-01 第 4.2 节）。其他模块的状态由各自的需求定义时再扩展。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// 待领取
    Pending,
    /// 初筛中
    Screening,
    /// 待补价
    Pricing,
    /// 简化表完成
    Shortlisted,
    /// 报告生成中
    Reporting,
    /// 待评审
    Reviewing,
    /// 已留
    Kept,
    /// 已砍
    Dropped,
    /// 待定
    Undecided,
    /// 排雷中
    Vetting,
    /// 定款
    Finalized,
}

impl Stage {
    pub const ALL: [Self; 11] = [
        Self::Pending,
        Self::Screening,
        Self::Pricing,
        Self::Shortlisted,
        Self::Reporting,
        Self::Reviewing,
        Self::Kept,
        Self::Dropped,
        Self::Undecided,
        Self::Vetting,
        Self::Finalized,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Screening => "screening",
            Self::Pricing => "pricing",
            Self::Shortlisted => "shortlisted",
            Self::Reporting => "reporting",
            Self::Reviewing => "reviewing",
            Self::Kept => "kept",
            Self::Dropped => "dropped",
            Self::Undecided => "undecided",
            Self::Vetting => "vetting",
            Self::Finalized => "finalized",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stage| stage.as_str() == value)
    }

    /// 允许的下一步。初筛时所有候选都找到 1688 价，可以跳过待补价。
    fn next(self) -> &'static [Self] {
        match self {
            Self::Pending => &[Self::Screening],
            Self::Screening => &[Self::Pricing, Self::Shortlisted],
            Self::Pricing => &[Self::Shortlisted],
            Self::Shortlisted => &[Self::Reporting],
            Self::Reporting => &[Self::Reviewing],
            Self::Reviewing => &[Self::Kept, Self::Dropped, Self::Undecided],
            Self::Undecided => &[Self::Kept, Self::Dropped],
            Self::Kept => &[Self::Vetting],
            Self::Vetting => &[Self::Finalized, Self::Dropped],
            Self::Dropped | Self::Finalized => &[],
        }
    }

    /// 留/砍/待定、排雷和定款是人的决定。
    fn decided_by_human(self) -> bool {
        matches!(
            self,
            Self::Kept | Self::Dropped | Self::Undecided | Self::Vetting | Self::Finalized
        )
    }

    /// 还没有评审结论，可以从头重跑。
    fn before_decision(self) -> bool {
        !self.decided_by_human()
    }

    fn closed(self) -> bool {
        matches!(self, Self::Dropped | Self::Finalized)
    }
}

/// 叠加在状态列上的挂起：暂停、取消或异常。阶段本身不变，解除后回到原状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Hold {
    Paused,
    Cancelled,
    Exception,
}

impl Hold {
    fn as_str(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::Cancelled => "cancelled",
            Self::Exception => "exception",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [Self::Paused, Self::Cancelled, Self::Exception]
            .into_iter()
            .find(|hold| hold.as_str() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExceptionKind {
    /// 数据源报错
    SourceError,
    /// 次数不足
    QuotaExhausted,
    /// 数据缺失
    DataMissing,
    /// 费率过期
    RateExpired,
}

impl ExceptionKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::SourceError => "sourceError",
            Self::QuotaExhausted => "quotaExhausted",
            Self::DataMissing => "dataMissing",
            Self::RateExpired => "rateExpired",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [
            Self::SourceError,
            Self::QuotaExhausted,
            Self::DataMissing,
            Self::RateExpired,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == value)
    }
}

/// 选品任务从哪里撒网。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Category,
    Keyword,
    Asin,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Self::Category => "category",
            Self::Keyword => "keyword",
            Self::Asin => "asin",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Category => "类目节点",
            Self::Keyword => "关键词",
            Self::Asin => "竞品 ASIN",
        }
    }
}

/// 选品任务的参数，存在 `input` 里。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionInput {
    pub source: Source,
    /// 类目节点路径、关键词或竞品 ASIN。
    pub value: String,
}

impl SelectionInput {
    fn normalized(self) -> Result<Self, String> {
        let value = self.value.trim();
        let value = match self.source {
            Source::Category => required(value, "类目节点")?,
            Source::Keyword => required(value, "关键词")?,
            Source::Asin => {
                let asin = value.to_ascii_uppercase();
                if asin.len() != 10 || !asin.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err("ASIN 应为 10 位字母或数字，例如 B0XXXXXXXX。".into());
                }
                asin
            }
        };
        Ok(Self {
            source: self.source,
            value,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    pub module: Module,
    /// 选品任务的标题由平台按撒网来源生成，这里的值不用。
    #[serde(default)]
    pub title: String,
    /// 任务参数；选品任务须为 [`SelectionInput`]。
    pub input: Value,
    /// 负责人。
    pub assignee: Option<String>,
    /// 指定交给哪个 Agent；为空表示任意 Agent 都可领取。
    pub agent: Option<String>,
}

/// 人在看板上的操作。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "action")]
pub enum Action {
    Assign {
        assignee: Option<String>,
        agent: Option<String>,
    },
    Pause,
    Resume,
    Cancel,
    /// 从「待领取」重新开始，已有证据和计算记录保留。
    Rerun,
    /// 人处理完异常，回到原状态。
    ResolveException,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAction {
    pub id: String,
    /// 读取时的版本。
    pub version: i64,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub module: Module,
    pub title: String,
    pub input: Value,
    pub status: Stage,
    pub hold: Option<Hold>,
    pub exception: Option<ExceptionKind>,
    /// 异常说明，由报告异常的一方填写。
    pub hold_note: Option<String>,
    pub assignee: Option<String>,
    pub agent: Option<String>,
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

/// 看板卡片：任务加上待人处理的数量。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardCard {
    #[serde(flatten)]
    pub task: Task,
    pub candidates: i64,
    /// 待人判定的 P2 风险，即该任务下未处理的 [`P2_REVIEW_KIND`] 建议。
    pub p2_pending: i64,
}

/// P2 风险待人判定的建议类型（需求-01 第 6.4 节）。
pub const P2_REVIEW_KIND: &str = "selection.p2Review";

/// 新建任务前预估次数消耗的参数表，键为 [`Source`]。
pub const QUOTA_ESTIMATE_TABLE: &str = "selection.quotaEstimate";

/// 新建任务前的次数预估，数值来自参数表。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum QuotaEstimate {
    Ready {
        units: String,
        param_id: String,
        param_version: u32,
        effective_from: String,
    },
    /// 参数缺失、过期或冲突时不估算，说明原因。
    Unavailable { reason: String },
}

const TASK_COLUMNS: &str = "id, module, title, input, status, hold, hold_reason, hold_note, \
     assignee, agent, version, updated_by, updated_at";
const RUN_COLUMNS: &str =
    "id, task_id, runner, started_at, ended_at, outcome, quota_used, error, version";

fn unreadable(column: usize) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(column, "ops_tasks".into(), rusqlite::types::Type::Text)
}

fn task_row(r: &Row<'_>) -> rusqlite::Result<(Task, String)> {
    let status = r.get::<_, String>(4)?;
    let hold = r.get::<_, Option<String>>(5)?;
    let reason = r.get::<_, Option<String>>(6)?;
    Ok((
        Task {
            id: r.get(0)?,
            module: Module::parse(&r.get::<_, String>(1)?),
            title: r.get(2)?,
            input: Value::Null,
            status: Stage::parse(&status).ok_or_else(|| unreadable(4))?,
            hold: hold
                .map(|hold| Hold::parse(&hold).ok_or_else(|| unreadable(5)))
                .transpose()?,
            exception: reason
                .map(|kind| ExceptionKind::parse(&kind).ok_or_else(|| unreadable(6)))
                .transpose()?,
            hold_note: r.get(7)?,
            assignee: r.get(8)?,
            agent: r.get(9)?,
            version: r.get(10)?,
            updated_by: r.get(11)?,
            updated_at: r.get(12)?,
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

/// 选品看板：全部选品任务，新建的在前。
pub fn board(conn: &Connection) -> Result<Vec<BoardCard>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {TASK_COLUMNS},
                (SELECT count(*) FROM ops_candidates c
                 WHERE c.task_id = ops_tasks.id AND c.deleted = 0),
                (SELECT count(*) FROM ops_suggestions s
                 WHERE s.task_id = ops_tasks.id AND s.deleted = 0
                   AND s.kind = ?1 AND s.status = 'pending')
             FROM ops_tasks WHERE module = 'selection' AND deleted = 0 ORDER BY id DESC"
        ))
        .map_err(db_error)?;
    let rows = stmt
        .query_map([P2_REVIEW_KIND], |r| {
            Ok((task_row(r)?, r.get::<_, i64>(13)?, r.get::<_, i64>(14)?))
        })
        .map_err(db_error)?;
    rows.map(|row| {
        let (task, candidates, p2_pending) = row.map_err(db_error)?;
        Ok(BoardCard {
            task: with_input(task)?,
            candidates,
            p2_pending,
        })
    })
    .collect()
}

/// 按参数表预估一个选品任务的次数消耗；`as_of` 为当天。
pub fn estimate_quota(
    conn: &Connection,
    source: Source,
    as_of: NaiveDate,
) -> Result<QuotaEstimate, String> {
    let snapshot = ParamSnapshot::resolve(&params::records(conn)?, as_of);
    let key = ParamKey::new(QUOTA_ESTIMATE_TABLE, source.as_str());
    Ok(match snapshot.number(&key) {
        Ok((units, param)) => QuotaEstimate::Ready {
            units: units.normalize().to_string(),
            param_id: param.id,
            param_version: param.version,
            effective_from: param.effective_from.to_string(),
        },
        Err(error) => QuotaEstimate::Unavailable {
            reason: error.to_string(),
        },
    })
}

fn optional_name(value: Option<String>) -> Option<String> {
    value
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// 新任务一律进入「待领取」。
pub fn create(conn: &mut Connection, actor: &Actor, input: NewTask) -> Result<Task, String> {
    let (title, task_input) = match input.module {
        Module::Selection => {
            let parsed: SelectionInput =
                serde_json::from_value(input.input).map_err(|_| "选品任务参数无效。")?;
            let parsed = parsed.normalized()?;
            let title = format!("{}：{}", parsed.source.label(), parsed.value);
            (title, serde_json::to_value(parsed).map_err(json_error)?)
        }
        _ => (input.title, input.input),
    };
    let id = new_id();
    write(conn, |tx| {
        tx.execute(
            "INSERT INTO ops_tasks
                (id, module, title, input, status, assignee, agent, updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                input.module.as_str(),
                required(&title, "任务标题")?,
                task_input.to_string(),
                Stage::Pending.as_str(),
                optional_name(input.assignee),
                optional_name(input.agent),
                actor.to_string(),
                now()
            ],
        )
        .map_err(db_error)?;
        audit::created(tx, actor, "ops_tasks", &id, 1)?;
        get(tx, &id)
    })
}

/// 在读取时的版本上修改任务并写审计；`apply` 校验并给出修改后的任务。
fn change(
    conn: &mut Connection,
    actor: &Actor,
    id: &str,
    version: i64,
    apply: impl FnOnce(&Task) -> Result<Task, String>,
) -> Result<Task, String> {
    write(conn, |tx| {
        let before = get(tx, id)?;
        if before.version != version {
            expect_current(0)?;
        }
        let next = apply(&before)?;
        if next == before {
            return Ok(before);
        }
        let changed = tx
            .execute(
                "UPDATE ops_tasks SET status = ?3, hold = ?4, hold_reason = ?5, hold_note = ?6,
                    assignee = ?7, agent = ?8,
                    version = version + 1, updated_by = ?9, updated_at = ?10
                 WHERE id = ?1 AND version = ?2 AND deleted = 0",
                params![
                    id,
                    version,
                    next.status.as_str(),
                    next.hold.map(Hold::as_str),
                    next.exception.map(ExceptionKind::as_str),
                    next.hold_note,
                    next.assignee,
                    next.agent,
                    actor.to_string(),
                    now()
                ],
            )
            .map_err(db_error)?;
        expect_current(changed)?;
        let after = get(tx, id)?;
        audit::updated(tx, actor, ("ops_tasks", id, after.version), &before, &after)?;
        Ok(after)
    })
}

fn released(task: &Task) -> Task {
    Task {
        hold: None,
        exception: None,
        hold_note: None,
        ..task.clone()
    }
}

fn require_running(task: &Task, action: &str) -> Result<(), String> {
    if task.status.closed() {
        return Err(format!("任务已结束，不能{action}。"));
    }
    match task.hold {
        None => Ok(()),
        Some(Hold::Paused) => Err(format!("任务已暂停，请先继续再{action}。")),
        Some(Hold::Cancelled) => Err(format!("任务已取消，不能{action}。")),
        Some(Hold::Exception) => Err(format!("任务有未处理的异常，请先处理再{action}。")),
    }
}

/// 人在看板上指派、暂停、继续、取消、重跑或处理异常。
pub fn act(conn: &mut Connection, actor: &Actor, input: TaskAction) -> Result<Task, String> {
    actor.require_human("修改任务")?;
    let action = input.action;
    change(conn, actor, &input.id, input.version, |task| match action {
        Action::Assign { assignee, agent } => Ok(Task {
            assignee: optional_name(assignee),
            agent: optional_name(agent),
            ..task.clone()
        }),
        Action::Pause => {
            require_running(task, "暂停")?;
            Ok(Task {
                hold: Some(Hold::Paused),
                ..task.clone()
            })
        }
        Action::Resume if task.hold == Some(Hold::Paused) => Ok(released(task)),
        Action::Resume => Err("只有已暂停的任务可以继续。".into()),
        Action::Cancel => {
            if !task.status.before_decision() {
                return Err("任务已有评审结论，不能取消；需要放弃请在评审中改为砍。".into());
            }
            if task.hold == Some(Hold::Cancelled) {
                return Err("任务已取消。".into());
            }
            Ok(Task {
                hold: Some(Hold::Cancelled),
                exception: None,
                hold_note: None,
                ..task.clone()
            })
        }
        Action::Rerun => {
            if !task.status.before_decision() {
                return Err("任务已有评审结论，不能重跑；需要重新筛选请新建任务。".into());
            }
            if task.status == Stage::Pending && task.hold.is_none() {
                return Err("任务还在待领取，无需重跑。".into());
            }
            Ok(Task {
                status: Stage::Pending,
                ..released(task)
            })
        }
        Action::ResolveException if task.hold == Some(Hold::Exception) => Ok(released(task)),
        Action::ResolveException => Err("该任务没有待处理的异常。".into()),
    })
}

/// Agent 或平台推进状态；留/砍/待定、排雷和定款只能由人决定。
pub fn advance(
    conn: &mut Connection,
    actor: &Actor,
    id: &str,
    version: i64,
    to: Stage,
) -> Result<Task, String> {
    if to.decided_by_human() {
        actor.require_human("评审结论、排雷和定款")?;
    }
    change(conn, actor, id, version, |task| {
        require_running(task, "推进")?;
        if !task.status.next().contains(&to) {
            return Err("任务不能从当前状态直接进入该状态。".into());
        }
        Ok(Task {
            status: to,
            ..task.clone()
        })
    })
}

/// 任一未结束的状态都可以进入异常，由人处理后回到原状态。
pub fn report_exception(
    conn: &mut Connection,
    actor: &Actor,
    id: &str,
    version: i64,
    kind: ExceptionKind,
    note: Option<String>,
) -> Result<Task, String> {
    change(conn, actor, id, version, |task| {
        require_running(task, "报告异常")?;
        Ok(Task {
            hold: Some(Hold::Exception),
            exception: Some(kind),
            hold_note: optional_name(note),
            ..task.clone()
        })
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
