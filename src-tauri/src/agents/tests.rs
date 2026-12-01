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
    assert_eq!(index.lookup(&created.token), Some(created.agent.id));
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
