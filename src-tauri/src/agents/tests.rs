use super::store::{self, append_audit};
use super::*;
use rusqlite::Connection;

fn row(id: &str) -> NewAgentRow {
    NewAgentRow {
        id: id.into(),
        name: format!("agent-{id}"),
        client: Client::ClaudeCode,
        platform: Platform::Macos,
        permission: Permission::Read,
        token_ref: format!("agent-{id}"),
        token_hash: format!("hash-{id}"),
    }
}

fn version(conn: &Connection, id: &str) -> i64 {
    conn.query_row("SELECT version FROM ops_agents WHERE id = ?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

#[test]
fn store_creates_and_reopens_keeping_rows() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    store::insert_agent(&conn, &row("a1")).unwrap();
    drop(conn);
    let conn = store::open(dir.path()).unwrap();
    let agents = store::list_agents(&conn).unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].client, Client::ClaudeCode);
    assert_eq!(agents[0].status, AgentStatus::Active);
    let v: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
}

#[test]
fn store_refuses_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    conn.pragma_update(None, "user_version", 2).unwrap();
    drop(conn);
    let err = store::open(dir.path()).unwrap_err();
    assert!(err.contains("无法降级"), "{err}");
}

#[test]
fn audit_is_append_only() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    store::insert_agent(&conn, &row("a1")).unwrap();
    append_audit(
        &conn,
        &AuditEntry {
            agent_id: Some("a1".into()),
            tool: "tools/list".into(),
            result: AuditResult::Denied,
            reason: Some("permission"),
            duration_ms: 3,
        },
    )
    .unwrap();
    assert!(conn
        .execute("UPDATE ops_audit_log SET tool='x'", [])
        .is_err());
    assert!(conn.execute("DELETE FROM ops_audit_log", []).is_err());
    let rows = store::recent_audit(&conn, 10).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tool, "tools/list");
    assert_eq!(rows[0].agent_name.as_deref(), Some("agent-a1"));
    assert_eq!(rows[0].result, AuditResult::Denied);
    assert_eq!(rows[0].reason.as_deref(), Some("permission"));
    assert_eq!(rows[0].duration_ms, 3);
}

#[test]
fn touch_last_call_keeps_version() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    store::insert_agent(&conn, &row("a1")).unwrap();
    let v0 = version(&conn, "a1");
    store::touch_last_call(&conn, "a1").unwrap();
    assert_eq!(version(&conn, "a1"), v0);
    assert!(store::list_agents(&conn).unwrap()[0].last_call_at.is_some());
    store::set_status(&conn, "a1", AgentStatus::Disabled).unwrap();
    assert_eq!(version(&conn, "a1"), v0 + 1);
    store::set_token_hash(&conn, "a1", "new").unwrap();
    assert_eq!(version(&conn, "a1"), v0 + 2);
}

#[test]
fn agent_hashes_excludes_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    store::insert_agent(&conn, &row("a1")).unwrap();
    store::insert_agent(&conn, &row("a2")).unwrap();
    store::set_status(&conn, "a2", AgentStatus::Disabled).unwrap();
    assert_eq!(
        store::agent_hashes(&conn).unwrap(),
        vec![("a1".to_string(), "hash-a1".to_string())]
    );
}

#[test]
fn enums_serialize_kebab_case() {
    assert_eq!(
        serde_json::to_string(&Permission::ReadSubmit).unwrap(),
        "\"read-submit\""
    );
    assert_eq!(
        serde_json::to_string(&Client::ClaudeCode).unwrap(),
        "\"claude-code\""
    );
}
