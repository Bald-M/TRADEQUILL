//! SQLite store for agent records and the append-only audit log.

use super::*;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;

const DATABASE: &str = "agent-access.sqlite3";
const SCHEMA_VERSION: i64 = 1;
const UPDATED_BY: &str = "local-user";

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn db_error(_: rusqlite::Error) -> String {
    "接入记录库操作失败，请重试。".into()
}

/// Opens (creating or migrating) the agent-access database in `dir`.
pub fn open(dir: &Path) -> Result<Connection, String> {
    std::fs::create_dir_all(dir).map_err(|_| "无法创建接入记录目录。".to_string())?;
    let mut conn =
        Connection::open(dir.join(DATABASE)).map_err(|_| "无法打开接入记录文件。".to_string())?;
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(db_error)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db_error)?;
    if version > SCHEMA_VERSION {
        return Err("接入记录文件来自更新版本的 TradeQuill，无法降级打开。".into());
    }
    if version == 0 {
        tx.execute_batch(
            "CREATE TABLE ops_agents (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                client TEXT NOT NULL CHECK (client IN ('claude-code','codex','dsh')),
                platform TEXT NOT NULL CHECK (platform IN ('macos','windows')),
                permission TEXT NOT NULL CHECK (permission IN ('read','read-submit')),
                status TEXT NOT NULL CHECK (status IN ('active','disabled')),
                token_ref TEXT NOT NULL,
                token_hash TEXT NOT NULL,
                last_call_at TEXT,
                version INTEGER NOT NULL DEFAULT 1,
                updated_by TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                deleted INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE ops_audit_log (
                id TEXT PRIMARY KEY,
                at TEXT NOT NULL,
                agent_id TEXT,
                tool TEXT NOT NULL,
                result TEXT NOT NULL CHECK (result IN ('ok','denied','error')),
                reason TEXT,
                duration_ms INTEGER NOT NULL
            );
            CREATE INDEX ops_audit_log_at ON ops_audit_log(at);
            CREATE TRIGGER ops_audit_log_no_update BEFORE UPDATE ON ops_audit_log
            BEGIN SELECT RAISE(ABORT, 'append-only'); END;
            CREATE TRIGGER ops_audit_log_no_delete BEFORE DELETE ON ops_audit_log
            BEGIN SELECT RAISE(ABORT, 'append-only'); END;
            PRAGMA user_version = 1;",
        )
        .map_err(db_error)?;
    }
    tx.commit().map_err(db_error)?;
    Ok(conn)
}

pub fn insert_agent(conn: &Connection, row: &NewAgentRow) -> Result<(), String> {
    let at = now();
    conn.execute(
        "INSERT INTO ops_agents (id, name, client, platform, permission, status, token_ref,
            token_hash, updated_by, updated_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7, ?8, ?9, ?9)",
        params![
            row.id,
            row.name,
            row.client.as_str(),
            row.platform.as_str(),
            row.permission.as_str(),
            row.token_ref,
            row.token_hash,
            UPDATED_BY,
            at
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

pub fn list_agents(conn: &Connection) -> Result<Vec<AgentRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, client, platform, permission, status, last_call_at, created_at
             FROM ops_agents WHERE deleted = 0 ORDER BY created_at, id",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, String>(7)?,
            ))
        })
        .map_err(db_error)?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, client, platform, permission, status, last_call_at, created_at) =
            row.map_err(db_error)?;
        let bad = || "接入记录包含无法识别的值。".to_string();
        out.push(AgentRecord {
            id,
            name,
            client: Client::parse(&client).ok_or_else(bad)?,
            platform: Platform::parse(&platform).ok_or_else(bad)?,
            permission: Permission::parse(&permission).ok_or_else(bad)?,
            status: AgentStatus::parse(&status).ok_or_else(bad)?,
            last_call_at,
            created_at,
        });
    }
    Ok(out)
}

/// `(id, token_hash)` of active agents only.
pub fn agent_hashes(conn: &Connection) -> Result<Vec<(String, String)>, String> {
    hashes_with_status(conn, AgentStatus::Active)
}

/// `(id, token_hash)` of disabled agents, so a disabled token can be told
/// apart from an unknown one.
pub fn disabled_agent_hashes(conn: &Connection) -> Result<Vec<(String, String)>, String> {
    hashes_with_status(conn, AgentStatus::Disabled)
}

fn hashes_with_status(
    conn: &Connection,
    status: AgentStatus,
) -> Result<Vec<(String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, token_hash FROM ops_agents
             WHERE status = ?1 AND deleted = 0 ORDER BY created_at, id",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map([status.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;
    Ok(rows)
}

/// `(status, token_hash)` of one non-deleted agent, read fresh from disk so
/// changes made by another TradeQuill instance are seen.
pub fn agent_auth(conn: &Connection, id: &str) -> Result<Option<(AgentStatus, String)>, String> {
    let row = conn
        .query_row(
            "SELECT status, token_hash FROM ops_agents WHERE id = ?1 AND deleted = 0",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(db_error)?;
    match row {
        None => Ok(None),
        Some((status, hash)) => {
            let status = AgentStatus::parse(&status)
                .ok_or_else(|| "接入记录包含无法识别的值。".to_string())?;
            Ok(Some((status, hash)))
        }
    }
}

fn expect_one(changed: usize) -> Result<(), String> {
    if changed == 1 {
        Ok(())
    } else {
        Err("找不到该 Agent。".into())
    }
}

pub fn set_status(conn: &Connection, id: &str, status: AgentStatus) -> Result<(), String> {
    let changed = conn
        .execute(
            "UPDATE ops_agents SET status = ?2, version = version + 1, updated_by = ?3,
                updated_at = ?4 WHERE id = ?1 AND deleted = 0",
            params![id, status.as_str(), UPDATED_BY, now()],
        )
        .map_err(db_error)?;
    expect_one(changed)
}

pub fn set_token_hash(conn: &Connection, id: &str, hash: &str) -> Result<(), String> {
    let changed = conn
        .execute(
            "UPDATE ops_agents SET token_hash = ?2, version = version + 1, updated_by = ?3,
                updated_at = ?4 WHERE id = ?1 AND deleted = 0",
            params![id, hash, UPDATED_BY, now()],
        )
        .map_err(db_error)?;
    expect_one(changed)
}

/// Local run state only: does not bump `version`.
pub fn touch_last_call(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE ops_agents SET last_call_at = ?2 WHERE id = ?1",
        params![id, now()],
    )
    .map_err(db_error)?;
    Ok(())
}

pub fn append_audit(conn: &Connection, entry: &AuditEntry) -> Result<(), String> {
    conn.execute(
        "INSERT INTO ops_audit_log (id, at, agent_id, tool, result, reason, duration_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            new_id(),
            now(),
            entry.agent_id,
            entry.tool,
            entry.result.as_str(),
            entry.reason,
            entry.duration_ms as i64
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

pub fn recent_audit(conn: &Connection, limit: u32) -> Result<Vec<AuditRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT l.at, a.name, l.tool, l.result, l.reason, l.duration_ms
             FROM ops_audit_log l LEFT JOIN ops_agents a ON a.id = l.agent_id
             ORDER BY l.at DESC, l.id DESC LIMIT ?1",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map([limit], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })
        .map_err(db_error)?;
    let mut out = Vec::new();
    for row in rows {
        let (at, agent_name, tool, result, reason, duration) = row.map_err(db_error)?;
        out.push(AuditRecord {
            at,
            agent_name,
            tool,
            result: AuditResult::parse(&result).ok_or("审计记录包含无法识别的值。")?,
            reason,
            duration_ms: duration.max(0) as u64,
        });
    }
    Ok(out)
}
