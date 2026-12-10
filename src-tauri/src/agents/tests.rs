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

// ---- registry ----

use super::registry::{self, NewAgentInput, TokenIndex};
use crate::ai::SecretStore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
struct MemoryStore(Mutex<HashMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(account.into(), secret.into());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

struct FailingStore;

impl SecretStore for FailingStore {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err("钥匙串不可用".into())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn input(name: &str, client: Client) -> NewAgentInput {
    NewAgentInput {
        name: name.into(),
        client,
        permission: Permission::Read,
    }
}

#[test]
fn create_returns_token_once_and_stores_only_hash() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let keys = MemoryStore::default();
    let index = TokenIndex::default();
    let created = registry::create(
        &conn,
        &keys,
        &index,
        input("我的 Claude", Client::ClaudeCode),
    )
    .unwrap();
    let token = created.token.clone();
    assert!(token.starts_with("tq_"));
    assert_eq!(token.len(), 46);
    let stored: String = conn
        .query_row(
            "SELECT token_hash FROM ops_agents WHERE id = ?1",
            [&created.agent.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, sha256_hex(&token));
    drop(conn);
    let bytes = std::fs::read(dir.path().join("agent-access.sqlite3")).unwrap();
    assert!(!bytes.windows(token.len()).any(|w| w == token.as_bytes()));
    assert_eq!(
        keys.get(&format!("agent-{}", created.agent.id)).unwrap(),
        Some(token.clone())
    );
    assert_eq!(
        registry::get_token(&keys, &created.agent.id).unwrap(),
        Some(token.clone())
    );
    assert_eq!(index.lookup(&token), Some(created.agent.id));
    assert_eq!(index.lookup("tq_wrong"), None);
}

#[test]
fn create_rolls_back_when_keychain_fails() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let index = TokenIndex::default();
    let err =
        registry::create(&conn, &FailingStore, &index, input("a", Client::Codex)).unwrap_err();
    assert!(err.contains("钥匙串"), "{err}");
    assert!(store::list_agents(&conn).unwrap().is_empty());
}

#[test]
fn one_active_agent_per_client() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let keys = MemoryStore::default();
    let index = TokenIndex::default();
    let first = registry::create(&conn, &keys, &index, input("a", Client::Codex)).unwrap();
    let err = registry::create(&conn, &keys, &index, input("b", Client::Codex)).unwrap_err();
    assert!(err.contains("已有启用中的"), "{err}");
    registry::set_status(&conn, &index, &first.agent.id, AgentStatus::Disabled).unwrap();
    registry::create(&conn, &keys, &index, input("b", Client::Codex)).unwrap();
    let err =
        registry::set_status(&conn, &index, &first.agent.id, AgentStatus::Active).unwrap_err();
    assert!(err.contains("已有启用中的"), "{err}");
}

#[test]
fn disable_and_reset_invalidate_old_token_immediately() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let keys = MemoryStore::default();
    let index = TokenIndex::default();
    let created = registry::create(&conn, &keys, &index, input("a", Client::Dsh)).unwrap();
    let id = created.agent.id.clone();
    assert_eq!(index.lookup(&created.token), Some(id.clone()));
    registry::set_status(&conn, &index, &id, AgentStatus::Disabled).unwrap();
    assert_eq!(index.lookup(&created.token), None);
    registry::set_status(&conn, &index, &id, AgentStatus::Active).unwrap();
    assert_eq!(index.lookup(&created.token), Some(id.clone()));
    let reset = registry::reset_token(&conn, &keys, &index, &id).unwrap();
    assert_ne!(reset.token, created.token);
    assert_eq!(index.lookup(&created.token), None);
    assert_eq!(index.lookup(&reset.token), Some(id.clone()));
    assert_eq!(registry::get_token(&keys, &id).unwrap(), Some(reset.token));
}

#[test]
fn reset_keeps_old_token_when_keychain_fails() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let keys = MemoryStore::default();
    let index = TokenIndex::default();
    let created = registry::create(&conn, &keys, &index, input("a", Client::Dsh)).unwrap();
    registry::reset_token(&conn, &FailingStore, &index, &created.agent.id).unwrap_err();
    assert_eq!(index.lookup(&created.token), Some(created.agent.id.clone()));
    let (_, hash) = store::agent_auth(&conn, &created.agent.id)
        .unwrap()
        .unwrap();
    assert_eq!(hash, sha256_hex(&created.token));
}

#[test]
fn failed_reload_revokes_changed_entry() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let keys = MemoryStore::default();
    let index = TokenIndex::default();
    let a = registry::create(&conn, &keys, &index, input("a", Client::Dsh)).unwrap();
    let b = registry::create(&conn, &keys, &index, input("b", Client::Codex)).unwrap();
    // A connection without the schema makes every reload fail.
    let broken = Connection::open_in_memory().unwrap();
    index
        .reload_after_change(&broken, &a.agent.id, registry::Revoke::Disable)
        .unwrap_err();
    assert_eq!(
        index.identify(&a.token),
        registry::TokenMatch::Disabled(a.agent.id.clone())
    );
    index
        .reload_after_change(&broken, &b.agent.id, registry::Revoke::Forget)
        .unwrap_err();
    assert_eq!(index.identify(&b.token), registry::TokenMatch::Unknown);
}

#[test]
fn created_agent_debug_hides_token() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let index = TokenIndex::default();
    let created = registry::create(
        &conn,
        &MemoryStore::default(),
        &index,
        input("a", Client::Dsh),
    )
    .unwrap();
    let debug = format!("{created:?}");
    assert!(!debug.contains(&created.token));
    assert!(debug.contains("[已隐藏]"));
}

#[test]
fn name_validation() {
    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(dir.path()).unwrap();
    let keys = MemoryStore::default();
    let index = TokenIndex::default();
    assert!(registry::create(&conn, &keys, &index, input("  ", Client::Codex)).is_err());
    let long = "长".repeat(41);
    assert!(registry::create(&conn, &keys, &index, input(&long, Client::Codex)).is_err());
    let ok = "长".repeat(40);
    registry::create(&conn, &keys, &index, input(&ok, Client::Codex)).unwrap();
}

// ---- server ----

use super::server::{self, AgentRuntime, AgentSettings, ServiceState};
use serde_json::{json, Value};

const ACCEPT: &str = "application/json, text/event-stream";

struct Rpc {
    http: reqwest::Client,
    port: u16,
    token: Option<String>,
    session: Option<String>,
}

impl Rpc {
    fn new(port: u16, token: Option<&str>) -> Self {
        Rpc {
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap(),
            port,
            token: token.map(str::to_string),
            session: None,
        }
    }

    fn request(&self, body: &Value) -> reqwest::RequestBuilder {
        let mut req = self
            .http
            .post(format!("http://127.0.0.1:{}/mcp", self.port))
            .header("Accept", ACCEPT)
            .header("Content-Type", "application/json")
            .body(body.to_string());
        if let Some(token) = &self.token {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        if let Some(session) = &self.session {
            req = req.header("Mcp-Session-Id", session);
        }
        req
    }

    /// Sends a JSON-RPC request and returns the response message (JSON or SSE).
    async fn call(&self, body: Value) -> (u16, Value) {
        let resp = self.request(&body).send().await.unwrap();
        let status = resp.status().as_u16();
        (status, parse_rpc(&resp.text().await.unwrap()))
    }

    async fn initialize(&mut self) {
        let resp = self
            .request(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "test", "version": "1" }
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        self.session = resp
            .headers()
            .get("mcp-session-id")
            .map(|v| v.to_str().unwrap().to_string());
        assert!(self.session.is_some());
        let _ = resp.text().await.unwrap();
        let resp = self
            .request(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .send()
            .await
            .unwrap();
        assert!(resp.status().is_success(), "{}", resp.status());
    }

    async fn whoami(&self) -> (u16, Value) {
        self.call(json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "whoami", "arguments": {} }
        }))
        .await
    }
}

fn parse_rpc(text: &str) -> Value {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return value;
    }
    text.lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
        .find(|v| v.get("result").is_some() || v.get("error").is_some())
        .unwrap_or(Value::Null)
}

async fn running(dir: &std::path::Path) -> (AgentRuntime, u16) {
    let runtime = AgentRuntime::default();
    match runtime.start_on(dir.to_path_buf(), 0).await {
        ServiceState::Running { port } => (runtime, port),
        other => panic!("not running: {other:?}"),
    }
}

fn register(
    dir: &std::path::Path,
    runtime: &AgentRuntime,
    name: &str,
    client: Client,
) -> registry::CreatedAgent {
    let conn = store::open(dir).unwrap();
    registry::create(
        &conn,
        &MemoryStore::default(),
        runtime.index(),
        input(name, client),
    )
    .unwrap()
}

fn latest_audit(dir: &std::path::Path, n: u32) -> Vec<AuditRecord> {
    store::recent_audit(&store::open(dir).unwrap(), n).unwrap()
}

#[tokio::test]
async fn whoami_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    assert_eq!(runtime.state(), ServiceState::Running { port });
    let created = register(dir.path(), &runtime, "我的 Claude", Client::ClaudeCode);
    let mut rpc = Rpc::new(port, Some(&created.token));
    rpc.initialize().await;
    let (status, msg) = rpc.whoami().await;
    assert_eq!(status, 200, "{msg}");
    let text = msg["result"]["content"][0]["text"].as_str().unwrap();
    let who: Value = serde_json::from_str(text).unwrap();
    assert_eq!(who["name"], "我的 Claude");
    assert_eq!(who["client"], "claude-code");
    assert_eq!(who["permission"], "read");
    assert_eq!(who["platform"], Platform::current().as_str());
    assert_eq!(
        who["server"],
        format!("TradeQuill {}", env!("CARGO_PKG_VERSION"))
    );
    let audit = latest_audit(dir.path(), 1);
    assert_eq!(audit[0].tool, "whoami");
    assert_eq!(audit[0].result, AuditResult::Ok);
    assert_eq!(audit[0].agent_name.as_deref(), Some("我的 Claude"));
    let conn = store::open(dir.path()).unwrap();
    assert!(store::list_agents(&conn).unwrap()[0].last_call_at.is_some());
    runtime.stop().await;
}

#[tokio::test]
async fn rejects_missing_wrong_and_disabled_tokens() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let disabled = register(dir.path(), &runtime, "b", Client::Codex);
    let conn = store::open(dir.path()).unwrap();
    registry::set_status(
        &conn,
        runtime.index(),
        &disabled.agent.id,
        AgentStatus::Disabled,
    )
    .unwrap();
    let wrong = "tq_wrong_token_value";
    let cases = [
        (None, 401, "缺少令牌"),
        (Some(wrong), 401, "令牌无效"),
        (Some(disabled.token.as_str()), 403, "Agent 已停用"),
    ];
    for (token, code, reason) in cases {
        let resp = Rpc::new(port, token)
            .request(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), code, "{reason}");
        let body = resp.text().await.unwrap();
        if let Some(token) = token {
            assert!(!body.contains(token));
        }
        let audit = latest_audit(dir.path(), 1);
        assert_eq!(audit[0].result, AuditResult::Denied);
        assert_eq!(audit[0].reason.as_deref(), Some(reason));
        assert_eq!(audit[0].tool, "tools/list");
    }
    assert_eq!(latest_audit(dir.path(), 10).len(), 3);
    assert_eq!(
        latest_audit(dir.path(), 1)[0].agent_name.as_deref(),
        Some("b")
    );
    runtime.stop().await;
}

#[tokio::test]
async fn disabled_agent_rejected_on_existing_session() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let created = register(dir.path(), &runtime, "a", Client::Dsh);
    let mut rpc = Rpc::new(port, Some(&created.token));
    rpc.initialize().await;
    let conn = store::open(dir.path()).unwrap();
    registry::set_status(
        &conn,
        runtime.index(),
        &created.agent.id,
        AgentStatus::Disabled,
    )
    .unwrap();
    let (status, _) = rpc.whoami().await;
    assert_eq!(status, 403);
    let audit = latest_audit(dir.path(), 1);
    assert_eq!(audit[0].result, AuditResult::Denied);
    assert_eq!(audit[0].reason.as_deref(), Some("Agent 已停用"));
    assert_eq!(audit[0].tool, "whoami");
    runtime.stop().await;
}

async fn tools_list_status(port: u16, token: &str) -> u16 {
    Rpc::new(port, Some(token))
        .request(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn disable_from_other_instance_rejects_old_token() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let created = register(dir.path(), &runtime, "a", Client::Dsh);
    let mut rpc = Rpc::new(port, Some(&created.token));
    rpc.initialize().await;
    // Another instance: its own connection, not wired to this runtime's index.
    let other = store::open(dir.path()).unwrap();
    store::set_status(&other, &created.agent.id, AgentStatus::Disabled).unwrap();
    let (status, _) = rpc.whoami().await;
    assert_eq!(status, 403);
    let audit = latest_audit(dir.path(), 1);
    assert_eq!(audit[0].result, AuditResult::Denied);
    assert_eq!(audit[0].reason.as_deref(), Some("Agent 已停用"));
    // The mismatch triggered a reload: the index now knows it is disabled.
    assert_eq!(
        runtime.index().identify(&created.token),
        registry::TokenMatch::Disabled(created.agent.id.clone())
    );
    assert_eq!(tools_list_status(port, &created.token).await, 403);
    runtime.stop().await;
}

#[tokio::test]
async fn token_change_from_other_instance_rejects_old_token() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let created = register(dir.path(), &runtime, "a", Client::Dsh);
    let other = store::open(dir.path()).unwrap();
    store::set_token_hash(&other, &created.agent.id, &sha256_hex("tq_new")).unwrap();
    assert_eq!(tools_list_status(port, &created.token).await, 401);
    let audit = latest_audit(dir.path(), 1);
    assert_eq!(audit[0].result, AuditResult::Denied);
    assert_eq!(audit[0].reason.as_deref(), Some("令牌无效"));
    assert_eq!(
        runtime.index().identify(&created.token),
        registry::TokenMatch::Unknown
    );
    runtime.stop().await;
}

#[tokio::test]
async fn rejects_foreign_origin_and_host() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let created = register(dir.path(), &runtime, "a", Client::ClaudeCode);
    let rpc = Rpc::new(port, Some(&created.token));
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let resp = rpc
        .request(&body)
        .header("Origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);
    let resp = rpc
        .request(&body)
        .header("Host", format!("evil.example:{port}"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);
    let resp = rpc
        .request(&body)
        .header("Origin", "null")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);
    let audit = latest_audit(dir.path(), 3);
    assert!(audit
        .iter()
        .all(|a| a.result == AuditResult::Denied && a.reason.as_deref() == Some("来源不允许")));
    // Local origin and the localhost host name pass the gate.
    let mut ok = Rpc::new(port, Some(&created.token));
    ok.initialize().await;
    let resp = ok
        .request(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }))
        .header("Origin", format!("http://localhost:{port}"))
        .header("Host", format!("localhost:{port}"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    runtime.stop().await;
}

#[tokio::test]
async fn start_reports_port_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let runtime = AgentRuntime::default();
    let state = runtime.start_on(dir.path().to_path_buf(), port).await;
    match &state {
        ServiceState::Failed { port: p, reason } => {
            assert_eq!(*p, port);
            assert!(reason.contains("被占用"), "{reason}");
        }
        other => panic!("expected failure: {other:?}"),
    }
    assert_eq!(runtime.state(), state);
}

#[tokio::test]
async fn stop_then_start_restores_service() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let created = register(dir.path(), &runtime, "a", Client::Codex);
    assert_eq!(runtime.stop().await, ServiceState::Stopped);
    assert_eq!(runtime.state(), ServiceState::Stopped);
    let refused = Rpc::new(port, Some(&created.token))
        .request(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .send()
        .await;
    assert!(refused.is_err());
    assert_eq!(
        runtime.start_on(dir.path().to_path_buf(), port).await,
        ServiceState::Running { port }
    );
    let mut rpc = Rpc::new(port, Some(&created.token));
    rpc.initialize().await;
    let (status, msg) = rpc.whoami().await;
    assert_eq!(status, 200, "{msg}");
    runtime.stop().await;
}

#[test]
fn agent_settings_round_trip_and_port_range() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        server::load_settings(dir.path()).unwrap().port,
        server::DEFAULT_PORT
    );
    assert!(server::save_settings(dir.path(), AgentSettings { port: 80 }).is_err());
    server::save_settings(dir.path(), AgentSettings { port: 50000 }).unwrap();
    assert_eq!(server::load_settings(dir.path()).unwrap().port, 50000);
    let state = serde_json::to_value(ServiceState::Failed {
        port: 1,
        reason: "x".into(),
    })
    .unwrap();
    assert_eq!(state, json!({ "kind": "failed", "port": 1, "reason": "x" }));
}

#[tokio::test]
async fn foreign_origin_body_never_reaches_audit() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let created = register(dir.path(), &runtime, "a", Client::ClaudeCode);
    let method = "m".repeat(60 * 1024);
    let resp = Rpc::new(port, Some(&created.token))
        .request(&json!({ "jsonrpc": "2.0", "id": 1, "method": method }))
        .header("Origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);
    let audit = latest_audit(dir.path(), 1);
    assert_eq!(audit[0].reason.as_deref(), Some("来源不允许"));
    assert_eq!(audit[0].tool, "unknown");
    runtime.stop().await;
}

#[tokio::test]
async fn long_tool_name_on_bad_token_is_not_audited_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let name = "x".repeat(200);
    let resp = Rpc::new(port, Some("tq_wrong_token_value"))
        .request(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": name, "arguments": {} }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 401);
    let audit = latest_audit(dir.path(), 1);
    assert_eq!(audit[0].reason.as_deref(), Some("令牌无效"));
    assert_eq!(audit[0].tool, "unknown");
    runtime.stop().await;
}

#[tokio::test]
async fn probe_success_and_failures() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, port) = running(dir.path()).await;
    let created = register(dir.path(), &runtime, "我的 Claude", Client::ClaudeCode);
    let report = probe::run(port, created.token.clone()).await.unwrap();
    assert_eq!(report.name, "我的 Claude");
    assert_eq!(report.permission, Permission::Read);

    let err = probe::run(port, "tq_wrong".into()).await.unwrap_err();
    assert_eq!(err, "令牌不匹配，请重置令牌后更新环境变量。");

    let conn = store::open(dir.path()).unwrap();
    registry::set_status(
        &conn,
        runtime.index(),
        &created.agent.id,
        AgentStatus::Disabled,
    )
    .unwrap();
    let err = probe::run(port, created.token.clone()).await.unwrap_err();
    assert_eq!(err, "该 Agent 已停用。");

    runtime.stop().await;
    let err = probe::run(port, created.token.clone()).await.unwrap_err();
    assert_eq!(err, "MCP 服务未启动。");
    assert!(!err.contains(&created.token));
}
