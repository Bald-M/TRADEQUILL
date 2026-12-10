use amazon_core::{Breakdown, BreakdownLine, Calculation, ParamKey, ParamRef, ParamSnapshot};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::json;

use crate::candidates::{MetricInput, NewCandidate, Provenance};
use crate::evidence::{NewEvidence, NewUsage};
use crate::params::{Content, ParamInput, Status};
use crate::suggestions::{Basis, Decision, DecisionInput, NewSuggestion};
use crate::tasks::{Action, ExceptionKind, Hold, Module, NewTask, Source, Stage, TaskAction};
use crate::*;

fn db() -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    migrate(&tx).unwrap();
    migrate_board(&tx).unwrap();
    tx.commit().unwrap();
    conn
}

fn agent() -> Actor {
    Actor::Agent("a1".into())
}

fn human() -> Actor {
    Actor::local_human()
}

fn task(conn: &mut Connection) -> String {
    let input = NewTask {
        module: Module::Selection,
        title: "厨房小工具".into(),
        input: json!({ "source": "keyword", "value": "kitchen" }),
        assignee: None,
        agent: None,
    };
    tasks::create(conn, &human(), input).unwrap().id
}

fn evidence(conn: &mut Connection, task_id: &str) -> String {
    let input = NewEvidence {
        task_id: Some(task_id.into()),
        source: "sellersprite".into(),
        tool: "asin_detail".into(),
        arguments: json!({ "asin": "B0TEST" }),
        response: "{\"price\":9.9}".into(),
        device: "mac-1".into(),
        quota_used: 2,
    };
    evidence::record(conn, &agent(), input).unwrap()
}

fn candidate(conn: &mut Connection, task_id: &str) -> String {
    let input = NewCandidate {
        task_id: task_id.into(),
        marketplace: "US".into(),
        asin: "B0TEST".into(),
        title: "样品".into(),
    };
    candidates::create(conn, &agent(), input).unwrap()
}

fn metric(candidate_id: &str, value: &str, provenance: Provenance) -> MetricInput {
    MetricInput {
        candidate_id: candidate_id.into(),
        name: "price".into(),
        value: value.parse().unwrap(),
        unit: "USD".into(),
        provenance,
    }
}

fn param(id: Option<&str>, version: u32, value: &str, status: Status) -> ParamInput {
    ParamInput {
        id: id.map(Into::into),
        version,
        table: "screen_rule".into(),
        key: "monopoly_max".into(),
        content: Content::Number(value.into()),
        effective_from: "2026-01-01".into(),
        effective_to: None,
        status,
        document: Some("https://example.com".into()),
    }
}

fn calculation(params: Vec<ParamRef>) -> Calculation<String> {
    Calculation {
        result: "10.10".into(),
        breakdown: Breakdown {
            as_of: "2026-06-01".parse().unwrap(),
            lines: vec![BreakdownLine {
                item: "阈值".into(),
                value: "0.60".parse().unwrap(),
                unit: "".into(),
                params,
            }],
        },
    }
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn ops_tables(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .unwrap();
    let names = stmt.query_map([], |r| r.get(0)).unwrap();
    names.collect::<Result<_, _>>().unwrap()
}

/// 走一遍全部写接口。
fn write_everything(conn: &mut Connection) {
    let task_id = task(conn);
    let assign = TaskAction {
        id: task_id.clone(),
        version: 1,
        action: Action::Assign {
            assignee: Some("甲".into()),
            agent: None,
        },
    };
    tasks::act(conn, &human(), assign).unwrap();
    let run = tasks::start_run(conn, &agent(), &task_id).unwrap();
    let evidence_id = evidence(conn, &task_id);
    let usage = NewUsage {
        task_id: Some(task_id.clone()),
        evidence_id: Some(evidence_id.clone()),
        source: "sellersprite".into(),
        tool: "asin_detail".into(),
        quota_used: 0,
        cached: true,
    };
    evidence::record_usage(conn, &agent(), usage).unwrap();
    let candidate_id = candidate(conn, &task_id);
    let from_evidence = metric(
        &candidate_id,
        "9.90",
        Provenance::Evidence(evidence_id.clone()),
    );
    candidates::set_metric(conn, &agent(), from_evidence).unwrap();
    params::save(conn, &human(), param(None, 1, "0.60", Status::Active)).unwrap();
    let snapshot = ParamSnapshot::resolve(
        &params::records(conn).unwrap(),
        "2026-06-01".parse().unwrap(),
    );
    let (_, reference) = snapshot
        .number(&ParamKey::new("screen_rule", "monopoly_max"))
        .unwrap();
    let calculation_id = params::record_calculation(
        conn,
        &Actor::Platform,
        Some(task_id.clone()),
        "test",
        &json!({ "price": "9.90" }),
        &calculation(vec![reference.clone()]),
    )
    .unwrap();
    let from_calculation = metric(
        &candidate_id,
        "10.10",
        Provenance::Calculation(calculation_id.clone()),
    );
    candidates::set_metric(conn, &Actor::Platform, from_calculation).unwrap();
    let suggestion = NewSuggestion {
        task_id: Some(task_id),
        kind: "price".into(),
        params: json!({ "price": "9.50" }),
        basis: Basis {
            evidence: vec![evidence_id],
            calculations: vec![calculation_id],
        },
    };
    let suggestion = suggestions::create(conn, &agent(), suggestion).unwrap();
    let decision = DecisionInput {
        id: suggestion.id,
        version: 1,
        decision: Decision::Modify {
            params: json!({ "price": "9.60" }),
        },
        reason: "先小步".into(),
    };
    suggestions::decide(conn, &human(), decision).unwrap();
    tasks::finish_run(conn, &agent(), &run.id, 2, None).unwrap();
}

#[test]
fn every_row_has_uuid7_and_sync_columns() {
    let mut conn = db();
    write_everything(&mut conn);
    let tables = ops_tables(&conn);
    assert_eq!(tables.len(), 10);
    for table in tables {
        assert!(table.starts_with("ops_"), "{table}");
        let rows: Vec<String> = conn
            .prepare(&format!("SELECT id FROM {table}"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!rows.is_empty(), "{table}");
        for id in rows {
            let version = uuid::Uuid::parse_str(&id).unwrap().get_version_num();
            assert_eq!(version, 7, "{table}");
        }
        let incomplete = format!(
            "SELECT count(*) FROM {table}
             WHERE version < 1 OR updated_by = '' OR updated_at = '' OR deleted <> 0"
        );
        assert_eq!(count(&conn, &incomplete), 0, "{table}");
    }
}

/// 每个表的每一行的每个版本都有且只有一条审计，操作人一致。
#[test]
fn every_write_is_audited_once_with_its_actor() {
    let mut conn = db();
    write_everything(&mut conn);
    let mut expected = 0;
    for table in ops_tables(&conn) {
        if table == "ops_audit_log" {
            continue;
        }
        // 参数每个版本是一行；其余表一行累计 version 次写入。
        expected += if table == "ops_params" {
            count(&conn, "SELECT count(*) FROM ops_params")
        } else {
            count(&conn, &format!("SELECT sum(version) FROM {table}"))
        };
        let unmatched = format!(
            "SELECT count(*) FROM {table} t WHERE NOT EXISTS (
                SELECT 1 FROM ops_audit_log a WHERE a.entity = '{table}' AND a.entity_id = t.id
                  AND a.entity_version = t.version AND a.updated_by = t.updated_by)"
        );
        assert_eq!(count(&conn, &unmatched), 0, "{table}");
    }
    assert_eq!(count(&conn, "SELECT count(*) FROM ops_audit_log"), expected);
    let entries = audit::list(&conn).unwrap();
    assert_eq!(entries.len() as i64, expected);
    let metric_update = entries
        .iter()
        .find(|e| e.entity == "ops_metrics" && e.action == "update")
        .unwrap();
    let detail = metric_update.detail.as_ref().unwrap();
    assert_eq!(detail["before"]["value"], "9.90");
    assert_eq!(detail["after"]["value"], "10.10");
}

#[test]
fn audit_log_is_append_only() {
    let mut conn = db();
    task(&mut conn);
    for sql in [
        "UPDATE ops_audit_log SET updated_by = 'x'",
        "DELETE FROM ops_audit_log",
        "INSERT OR REPLACE INTO ops_audit_log
            SELECT id, action, 'x', entity_id, entity_version, detail, version, updated_by,
                updated_at, deleted FROM ops_audit_log",
    ] {
        let error = conn.execute(sql, []).unwrap_err().to_string();
        assert!(error.contains("append-only"), "{sql}: {error}");
    }
    assert_eq!(audit::list(&conn).unwrap()[0].entity, "ops_tasks");
}

#[test]
fn failed_write_leaves_no_audit() {
    let mut conn = db();
    assert!(tasks::start_run(&mut conn, &agent(), "missing").is_err());
    let task_id = task(&mut conn);
    let mut second = || {
        let input = NewCandidate {
            task_id: task_id.clone(),
            marketplace: "US".into(),
            asin: "B0TEST".into(),
            title: "样品".into(),
        };
        candidates::create(&mut conn, &agent(), input)
    };
    second().unwrap();
    assert!(second().is_err());
    assert_eq!(audit::list(&conn).unwrap().len(), 2);
}

#[test]
fn metric_must_point_to_exactly_one_existing_source() {
    let mut conn = db();
    let task_id = task(&mut conn);
    let candidate_id = candidate(&mut conn, &task_id);
    let missing = metric(&candidate_id, "1", Provenance::Evidence("missing".into()));
    assert!(candidates::set_metric(&mut conn, &agent(), missing).is_err());
    let evidence_id = evidence(&mut conn, &task_id);
    let insert = |evidence: Option<&str>, calculation: Option<&str>| {
        conn.execute(
            "INSERT INTO ops_metrics (id, candidate_id, name, value, unit, evidence_id,
                calculation_id, updated_by, updated_at) VALUES ('m', ?1, 'x', '1', '', ?2, ?3,
                'u', 't')",
            rusqlite::params![candidate_id, evidence, calculation],
        )
    };
    assert!(insert(None, None).is_err());
    conn.execute(
        "INSERT INTO ops_calculations (id, kind, input, as_of, param_refs, output, breakdown,
            updated_by, updated_at) VALUES ('c', 'k', '{}', 'd', '[]', '{}', '[]', 'u', 't')",
        [],
    )
    .unwrap();
    assert!(insert(Some(&evidence_id), Some("c")).is_err());
    assert!(insert(Some(&evidence_id), None).is_ok());
}

#[test]
fn evidence_keeps_the_raw_response_and_its_hash() {
    let mut conn = db();
    let task_id = task(&mut conn);
    let id = evidence(&mut conn, &task_id);
    let saved = evidence::get(&conn, &id).unwrap();
    assert_eq!(saved.response, "{\"price\":9.9}");
    assert_eq!(
        saved.response_hash,
        "4bdbe616a1c5a47155f4732f835505449177b59bced6133135761f4b5e0505a7"
    );
    assert_eq!(saved.arguments, json!({ "asin": "B0TEST" }));
    assert_eq!((saved.device.as_str(), saved.quota_used), ("mac-1", 2));
    assert_eq!(saved.requested_by, "agent:a1");
    let ledger = "SELECT sum(quota_used) FROM ops_usage WHERE evidence_id IS NOT NULL";
    assert_eq!(count(&conn, ledger), 2);
}

#[test]
fn calculation_stores_input_param_versions_output_and_breakdown() {
    let mut conn = db();
    write_everything(&mut conn);
    let id: String = conn
        .query_row("SELECT id FROM ops_calculations", [], |r| r.get(0))
        .unwrap();
    let saved = params::get_calculation(&conn, &id).unwrap();
    assert_eq!(saved.input, json!({ "price": "9.90" }));
    assert_eq!(saved.output, json!("10.10"));
    assert_eq!(saved.as_of, "2026-06-01");
    assert_eq!(saved.param_refs[0]["version"], 1);
    assert_eq!(saved.param_refs[0]["key"], "monopoly_max");
    assert_eq!(saved.breakdown[0]["value"], "0.60");
    assert_eq!(saved.breakdown[0]["params"], saved.param_refs);

    let unknown = ParamRef {
        id: "missing".into(),
        version: 1,
        key: ParamKey::new("t", "k"),
        effective_from: "2026-01-01".parse().unwrap(),
        effective_to: None,
    };
    let error = params::record_calculation(
        &mut conn,
        &Actor::Platform,
        None,
        "test",
        &json!({}),
        &calculation(vec![unknown]),
    )
    .unwrap_err();
    assert!(error.contains("不在参数表里"));
}

#[test]
fn params_keep_old_versions_and_only_humans_activate() {
    let mut conn = db();
    let draft = params::save(&mut conn, &agent(), param(None, 1, "0.60", Status::Pending)).unwrap();
    let active = |actor: &Actor, conn: &mut Connection| {
        params::save(
            conn,
            actor,
            param(Some(&draft.id), 2, "0.60", Status::Active),
        )
    };
    assert!(active(&agent(), &mut conn)
        .unwrap_err()
        .contains("需要人确认"));
    let confirmed = active(&human(), &mut conn).unwrap();
    assert_eq!(confirmed.entered_by, "agent:a1");
    assert_eq!(confirmed.confirmed_by.as_deref(), Some("human:local"));
    // 读回的内容（含确认时间）与保存的一致，旧版本仍在。
    let listed = params::list(&conn).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].status, "pending");
    assert!(listed[1].confirmed_at.is_some());
    assert!(active(&human(), &mut conn).is_err(), "版本已过期");
    let overlapping = params::save(&mut conn, &human(), param(None, 1, "0.5", Status::Draft));
    assert!(overlapping.unwrap_err().contains("重叠"));
    // 在已生效版本上再存一版会让它退出计算，Agent 不能这样做。
    let over_active = |actor: &Actor, conn: &mut Connection| {
        params::save(
            conn,
            actor,
            param(Some(&draft.id), 3, "0.70", Status::Pending),
        )
    };
    assert!(over_active(&agent(), &mut conn)
        .unwrap_err()
        .contains("需要人确认"));
    assert_eq!(over_active(&human(), &mut conn).unwrap().version, 3);
    // 自带的编号必须是已有参数，否则主键不是平台生成的 UUIDv7。
    let made_up = params::save(
        &mut conn,
        &human(),
        param(Some("p1"), 1, "0.5", Status::Draft),
    );
    assert!(made_up.unwrap_err().contains("不存在"));
}

#[test]
fn calculation_only_references_active_params_covering_its_date() {
    let mut conn = db();
    let pending =
        params::save(&mut conn, &agent(), param(None, 1, "0.60", Status::Pending)).unwrap();
    let reference = ParamRef {
        id: pending.id.clone(),
        version: 1,
        key: ParamKey::new("screen_rule", "monopoly_max"),
        effective_from: "2026-01-01".parse().unwrap(),
        effective_to: None,
    };
    let error = params::record_calculation(
        &mut conn,
        &Actor::Platform,
        None,
        "screen",
        &json!({}),
        &calculation(vec![reference.clone()]),
    )
    .unwrap_err();
    assert!(error.contains("未生效"));

    // 生效后可以引用；人作废之后旧的生效版本不能再进入新的计算记录。
    let save = |version, status, conn: &mut Connection| {
        params::save(
            conn,
            &human(),
            param(Some(&pending.id), version, "0.60", status),
        )
        .unwrap()
    };
    save(2, Status::Active, &mut conn);
    let active = ParamRef {
        version: 2,
        ..reference
    };
    let record = |conn: &mut Connection| {
        params::record_calculation(
            conn,
            &Actor::Platform,
            None,
            "screen",
            &json!({}),
            &calculation(vec![active.clone()]),
        )
    };
    assert!(record(&mut conn).is_ok());
    save(3, Status::Voided, &mut conn);
    assert!(record(&mut conn).unwrap_err().contains("取代"));
}

fn act(conn: &mut Connection, id: &str, action: Action) -> Result<tasks::Task, String> {
    let version = tasks::get(conn, id).unwrap().version;
    let input = TaskAction {
        id: id.into(),
        version,
        action,
    };
    tasks::act(conn, &human(), input)
}

fn advance(
    conn: &mut Connection,
    actor: &Actor,
    id: &str,
    to: Stage,
) -> Result<tasks::Task, String> {
    let version = tasks::get(conn, id).unwrap().version;
    tasks::advance(conn, actor, id, version, to)
}

#[test]
fn stale_task_version_is_rejected() {
    let mut conn = db();
    let id = task(&mut conn);
    let mut assign = |version| {
        let input = TaskAction {
            id: id.clone(),
            version,
            action: Action::Assign {
                assignee: Some(" ".into()),
                agent: Some(" claude ".into()),
            },
        };
        tasks::act(&mut conn, &human(), input)
    };
    let saved = assign(1).unwrap();
    assert_eq!(
        (saved.version, saved.assignee, saved.agent.as_deref()),
        (2, None, Some("claude"))
    );
    assert!(assign(1).unwrap_err().contains("刷新"));
}

#[test]
fn new_tasks_start_pending_with_a_checked_source() {
    let mut conn = db();
    let mut create = |input| {
        let input = NewTask {
            module: Module::Selection,
            title: "竞品".into(),
            input,
            assignee: None,
            agent: Some("codex".into()),
        };
        tasks::create(&mut conn, &human(), input)
    };
    let created = create(json!({ "source": "asin", "value": " b0abc12345 " })).unwrap();
    assert_eq!(created.status, Stage::Pending);
    assert_eq!(
        created.input,
        json!({ "source": "asin", "value": "B0ABC12345" })
    );
    assert_eq!(created.title, "竞品 ASIN：B0ABC12345");
    assert!(create(json!({ "source": "asin", "value": "B0-1" }))
        .unwrap_err()
        .contains("ASIN"));
    assert!(create(json!({ "source": "category", "value": " " }))
        .unwrap_err()
        .contains("类目"));
    assert!(create(json!({ "keyword": "kitchen" })).is_err());
}

#[test]
fn stages_follow_the_board_and_humans_decide() {
    let mut conn = db();
    let id = task(&mut conn);
    assert!(advance(&mut conn, &agent(), &id, Stage::Reviewing)
        .unwrap_err()
        .contains("不能"));
    for stage in [
        Stage::Screening,
        Stage::Pricing,
        Stage::Shortlisted,
        Stage::Reporting,
        Stage::Reviewing,
    ] {
        assert_eq!(
            advance(&mut conn, &agent(), &id, stage).unwrap().status,
            stage
        );
    }
    for stage in [Stage::Kept, Stage::Dropped, Stage::Undecided] {
        assert!(advance(&mut conn, &agent(), &id, stage)
            .unwrap_err()
            .contains("人确认"));
    }
    for stage in [
        Stage::Undecided,
        Stage::Kept,
        Stage::Vetting,
        Stage::Finalized,
    ] {
        advance(&mut conn, &human(), &id, stage).unwrap();
    }
    assert!(act(&mut conn, &id, Action::Pause)
        .unwrap_err()
        .contains("已结束"));
    assert!(act(&mut conn, &id, Action::Cancel).is_err());
    assert!(act(&mut conn, &id, Action::Rerun)
        .unwrap_err()
        .contains("评审结论"));
}

#[test]
fn decided_tasks_cannot_be_cancelled_and_unchanged_assigns_do_not_write() {
    let mut conn = db();
    let id = task(&mut conn);
    for stage in [
        Stage::Screening,
        Stage::Shortlisted,
        Stage::Reporting,
        Stage::Reviewing,
    ] {
        advance(&mut conn, &agent(), &id, stage).unwrap();
    }
    advance(&mut conn, &human(), &id, Stage::Kept).unwrap();
    assert!(act(&mut conn, &id, Action::Cancel)
        .unwrap_err()
        .contains("评审结论"));
    let audits = count(&conn, "SELECT count(*) FROM ops_audit_log");
    let same = Action::Assign {
        assignee: None,
        agent: Some(" ".into()),
    };
    assert_eq!(act(&mut conn, &id, same).unwrap().version, 6);
    assert_eq!(count(&conn, "SELECT count(*) FROM ops_audit_log"), audits);
}

#[test]
fn screening_may_skip_pricing_when_all_prices_are_found() {
    let mut conn = db();
    let id = task(&mut conn);
    advance(&mut conn, &agent(), &id, Stage::Screening).unwrap();
    let task = advance(&mut conn, &agent(), &id, Stage::Shortlisted).unwrap();
    assert_eq!(task.status, Stage::Shortlisted);
}

#[test]
fn exceptions_hold_the_stage_until_a_human_resolves_them() {
    let mut conn = db();
    let id = task(&mut conn);
    advance(&mut conn, &agent(), &id, Stage::Screening).unwrap();
    advance(&mut conn, &agent(), &id, Stage::Pricing).unwrap();
    let version = tasks::get(&conn, &id).unwrap().version;
    let held = tasks::report_exception(
        &mut conn,
        &agent(),
        &id,
        version,
        ExceptionKind::RateExpired,
        Some("头程报价已过期".into()),
    )
    .unwrap();
    assert_eq!(
        (held.status, held.hold, held.exception),
        (
            Stage::Pricing,
            Some(Hold::Exception),
            Some(ExceptionKind::RateExpired)
        )
    );
    assert!(advance(&mut conn, &agent(), &id, Stage::Shortlisted)
        .unwrap_err()
        .contains("异常"));
    let resolve = TaskAction {
        id: id.clone(),
        version: held.version,
        action: Action::ResolveException,
    };
    assert!(tasks::act(&mut conn, &agent(), resolve)
        .unwrap_err()
        .contains("人确认"));
    let resolved = act(&mut conn, &id, Action::ResolveException).unwrap();
    assert_eq!(
        (
            resolved.status,
            resolved.hold,
            resolved.exception,
            resolved.hold_note
        ),
        (Stage::Pricing, None, None, None)
    );
    assert!(act(&mut conn, &id, Action::ResolveException).is_err());
}

#[test]
fn pause_cancel_and_rerun() {
    let mut conn = db();
    let id = task(&mut conn);
    assert!(act(&mut conn, &id, Action::Rerun)
        .unwrap_err()
        .contains("无需"));
    assert!(act(&mut conn, &id, Action::Resume).is_err());
    advance(&mut conn, &agent(), &id, Stage::Screening).unwrap();

    let paused = act(&mut conn, &id, Action::Pause).unwrap();
    assert_eq!(
        (paused.status, paused.hold),
        (Stage::Screening, Some(Hold::Paused))
    );
    assert!(advance(&mut conn, &agent(), &id, Stage::Pricing)
        .unwrap_err()
        .contains("暂停"));
    assert_eq!(act(&mut conn, &id, Action::Resume).unwrap().hold, None);

    let cancelled = act(&mut conn, &id, Action::Cancel).unwrap();
    assert_eq!(cancelled.hold, Some(Hold::Cancelled));
    assert!(act(&mut conn, &id, Action::Pause)
        .unwrap_err()
        .contains("取消"));
    let rerun = act(&mut conn, &id, Action::Rerun).unwrap();
    assert_eq!((rerun.status, rerun.hold), (Stage::Pending, None));
}

#[test]
fn every_board_change_is_audited_with_before_and_after() {
    let mut conn = db();
    let id = task(&mut conn);
    advance(&mut conn, &agent(), &id, Stage::Screening).unwrap();
    act(&mut conn, &id, Action::Pause).unwrap();
    let entries = audit::list(&conn).unwrap();
    let pause = &entries[0];
    assert_eq!(
        (pause.actor.as_str(), pause.entity_version),
        ("human:local", 3)
    );
    let detail = pause.detail.as_ref().unwrap();
    assert_eq!(detail["before"]["hold"], json!(null));
    assert_eq!(detail["after"]["hold"], json!("paused"));
    assert_eq!(entries[1].actor, "agent:a1");
    assert_eq!(
        entries[1].detail.as_ref().unwrap()["after"]["status"],
        json!("screening")
    );
}

#[test]
fn board_counts_candidates_and_pending_p2_reviews() {
    let mut conn = db();
    let id = task(&mut conn);
    candidate(&mut conn, &id);
    let evidence_id = evidence(&mut conn, &id);
    for kind in [tasks::P2_REVIEW_KIND, tasks::P2_REVIEW_KIND, "price"] {
        let input = NewSuggestion {
            task_id: Some(id.clone()),
            kind: kind.into(),
            params: json!({}),
            basis: Basis {
                evidence: vec![evidence_id.clone()],
                calculations: vec![],
            },
        };
        suggestions::create(&mut conn, &agent(), input).unwrap();
    }
    let first = suggestions::list(&conn).unwrap().remove(0);
    let decision = DecisionInput {
        id: first.id,
        version: first.version,
        decision: Decision::Reject,
        reason: "已核实".into(),
    };
    suggestions::decide(&mut conn, &human(), decision).unwrap();
    let cost = NewTask {
        module: Module::Cost,
        title: "费率".into(),
        input: json!({}),
        assignee: None,
        agent: None,
    };
    tasks::create(&mut conn, &human(), cost).unwrap();

    let board = tasks::board(&conn).unwrap();
    assert_eq!(board.len(), 1, "only selection tasks");
    assert_eq!((board[0].candidates, board[0].p2_pending), (1, 1));
}

#[test]
fn quota_estimate_comes_from_the_param_table() {
    let mut conn = db();
    let today = "2026-12-10".parse().unwrap();
    let estimate = |conn: &Connection| tasks::estimate_quota(conn, Source::Keyword, today).unwrap();
    assert!(matches!(
        estimate(&conn),
        tasks::QuotaEstimate::Unavailable { reason } if reason.contains("没有已生效的参数")
    ));
    let input = ParamInput {
        id: None,
        version: 1,
        table: tasks::QUOTA_ESTIMATE_TABLE.into(),
        key: "keyword".into(),
        content: Content::Number("12.0".into()),
        effective_from: "2026-12-01".into(),
        effective_to: None,
        status: Status::Active,
        document: None,
    };
    let saved = params::save(&mut conn, &human(), input).unwrap();
    assert_eq!(
        estimate(&conn),
        tasks::QuotaEstimate::Ready {
            units: "12".into(),
            param_id: saved.id,
            param_version: 1,
            effective_from: "2026-12-01".into(),
        }
    );
    assert_eq!(
        serde_json::to_value(estimate(&conn)).unwrap()["paramVersion"],
        1
    );
}

#[test]
fn runs_finish_once() {
    let mut conn = db();
    let id = task(&mut conn);
    let run = tasks::start_run(&mut conn, &agent(), &id).unwrap();
    let failed =
        tasks::finish_run(&mut conn, &agent(), &run.id, 3, Some("次数不足".into())).unwrap();
    assert_eq!((failed.outcome.as_str(), failed.quota_used), ("failed", 3));
    assert!(tasks::finish_run(&mut conn, &agent(), &run.id, 0, None).is_err());
    assert_eq!(tasks::list_runs(&conn, &id).unwrap(), vec![failed]);
}

#[test]
fn suggestions_need_basis_and_a_human_decision() {
    let mut conn = db();
    let task_id = task(&mut conn);
    let evidence_id = evidence(&mut conn, &task_id);
    let mut create = |basis| {
        let input = NewSuggestion {
            task_id: None,
            kind: "price".into(),
            params: json!({}),
            basis,
        };
        suggestions::create(&mut conn, &agent(), input)
    };
    let basis = |id: &str| Basis {
        evidence: vec![id.into()],
        calculations: vec![],
    };
    assert!(create(Basis::default()).is_err());
    assert!(create(basis("missing")).is_err());
    let id = create(basis(&evidence_id)).unwrap().id;
    let mut decide = |actor: &Actor, reason: &str, version| {
        let input = DecisionInput {
            id: id.clone(),
            version,
            decision: Decision::Reject,
            reason: reason.into(),
        };
        suggestions::decide(&mut conn, actor, input)
    };
    assert!(decide(&agent(), "理由", 1).is_err());
    assert!(decide(&human(), " ", 1).is_err());
    let decided = decide(&human(), "利润不足", 1).unwrap();
    assert_eq!(decided.status, "rejected");
    assert!(decide(&human(), "再改", 2).is_err());
}

/// 运营表只引用运营表，不接触客户、询盘、报价、样品、订单。
#[test]
fn ops_tables_reference_only_ops_tables() {
    let conn = db();
    for table in ops_tables(&conn) {
        let targets: Vec<String> = conn
            .prepare(&format!("PRAGMA foreign_key_list({table})"))
            .unwrap()
            .query_map([], |r| r.get(2))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(targets.iter().all(|name| name.starts_with("ops_")));
    }
}
