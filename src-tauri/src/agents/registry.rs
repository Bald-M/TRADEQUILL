//! Agent registration, one-time tokens and the in-memory token index.

use super::store;
use super::*;
use crate::ai::SecretStore;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::RwLock;
use subtle::ConstantTimeEq;

pub const TOKEN_SERVICE: &str = "com.tradequill.desktop.agents";
const MAX_NAME_CHARS: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAgentInput {
    pub name: String,
    pub client: Client,
    pub permission: Permission,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedAgent {
    pub agent: AgentRecord,
    pub token: String,
}

impl std::fmt::Debug for CreatedAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreatedAgent")
            .field("agent", &self.agent)
            .field("token", &"[已隐藏]")
            .finish()
    }
}

/// Result of matching a presented token against registered agents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenMatch {
    Active(String),
    Disabled(String),
    Unknown,
}

/// Token hash -> (agent id, status). Only active entries authorize calls;
/// disabled entries let the server report "Agent 已停用". Cheap, thread-safe.
#[derive(Default)]
pub struct TokenIndex(RwLock<HashMap<String, (String, AgentStatus)>>);

impl TokenIndex {
    pub fn reload(&self, conn: &Connection) -> Result<(), String> {
        let active = store::agent_hashes(conn)?
            .into_iter()
            .map(|(id, hash)| (hash, (id, AgentStatus::Active)));
        let disabled = store::disabled_agent_hashes(conn)?
            .into_iter()
            .map(|(id, hash)| (hash, (id, AgentStatus::Disabled)));
        let map = disabled.chain(active).collect();
        *self.0.write().map_err(|_| lock_error())? = map;
        Ok(())
    }

    /// Reloads after a committed change to agent `id`. If the reload fails,
    /// the stale entry for `id` is revoked in memory so it fails closed:
    /// marked disabled (`Revoke::Disable`) or dropped (`Revoke::Forget`).
    pub(super) fn reload_after_change(
        &self,
        conn: &Connection,
        id: &str,
        revoke: Revoke,
    ) -> Result<(), String> {
        let result = self.reload(conn);
        if result.is_err() {
            let mut map = self.0.write().unwrap_or_else(|e| e.into_inner());
            match revoke {
                Revoke::Disable => map
                    .values_mut()
                    .filter(|(entry, _)| entry == id)
                    .for_each(|(_, status)| *status = AgentStatus::Disabled),
                Revoke::Forget => map.retain(|_, (entry, _)| entry != id),
            }
        }
        result
    }

    /// Agent id for a token of an active agent.
    #[cfg(test)]
    pub fn lookup(&self, token: &str) -> Option<String> {
        match self.identify(token) {
            TokenMatch::Active(id) => Some(id),
            _ => None,
        }
    }

    /// Compares against every stored hash in constant time per entry.
    pub fn identify(&self, token: &str) -> TokenMatch {
        let presented = hash_token(token);
        let Ok(map) = self.0.read() else {
            return TokenMatch::Unknown;
        };
        let mut found = TokenMatch::Unknown;
        for (hash, (id, status)) in map.iter() {
            if bool::from(hash.as_bytes().ct_eq(presented.as_bytes())) {
                found = match status {
                    AgentStatus::Active => TokenMatch::Active(id.clone()),
                    AgentStatus::Disabled => TokenMatch::Disabled(id.clone()),
                };
            }
        }
        found
    }
}

/// How to revoke an agent's in-memory entry when a reload fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Revoke {
    Disable,
    Forget,
}

fn lock_error() -> String {
    "令牌索引不可用，请重启应用。".into()
}

pub(super) fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "无法生成安全令牌。".to_string())?;
    Ok(format!("tq_{}", URL_SAFE_NO_PAD.encode(bytes)))
}

fn account(id: &str) -> String {
    format!("agent-{id}")
}

fn db_error(_: rusqlite::Error) -> String {
    "接入记录库操作失败，请重试。".into()
}

fn validate_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let count = name.chars().count();
    if count == 0 || count > MAX_NAME_CHARS {
        return Err(format!("名称需为 1–{MAX_NAME_CHARS} 个字符。"));
    }
    Ok(name.to_string())
}

fn ensure_client_free(
    conn: &Connection,
    client: Client,
    except: Option<&str>,
) -> Result<(), String> {
    let taken = store::list_agents(conn)?.into_iter().any(|a| {
        a.client == client && a.status == AgentStatus::Active && Some(a.id.as_str()) != except
    });
    if taken {
        return Err("该客户端已有启用中的 Agent，请先停用后再操作。".into());
    }
    Ok(())
}

fn find(conn: &Connection, id: &str) -> Result<AgentRecord, String> {
    store::list_agents(conn)?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| "找不到该 Agent。".to_string())
}

pub fn create(
    conn: &Connection,
    keys: &dyn SecretStore,
    index: &TokenIndex,
    input: NewAgentInput,
) -> Result<CreatedAgent, String> {
    let name = validate_name(&input.name)?;
    let id = uuid::Uuid::now_v7().to_string();
    let token = generate_token()?;
    let tx = conn.unchecked_transaction().map_err(db_error)?;
    ensure_client_free(&tx, input.client, None)?;
    store::insert_agent(
        &tx,
        &NewAgentRow {
            id: id.clone(),
            name,
            client: input.client,
            platform: Platform::current(),
            permission: input.permission,
            token_ref: account(&id),
            token_hash: hash_token(&token),
        },
    )?;
    // Dropping `tx` on error rolls the row back.
    keys.set(&account(&id), &token)?;
    tx.commit().map_err(db_error)?;
    index.reload(conn)?;
    Ok(CreatedAgent {
        agent: find(conn, &id)?,
        token,
    })
}

pub fn reset_token(
    conn: &Connection,
    keys: &dyn SecretStore,
    index: &TokenIndex,
    id: &str,
) -> Result<CreatedAgent, String> {
    find(conn, id)?;
    let token = generate_token()?;
    let tx = conn.unchecked_transaction().map_err(db_error)?;
    store::set_token_hash(&tx, id, &hash_token(&token))?;
    // If the keychain write fails, the old hash stays valid (tx rolls back).
    keys.set(&account(id), &token)?;
    tx.commit().map_err(db_error)?;
    index.reload_after_change(conn, id, Revoke::Forget)?;
    Ok(CreatedAgent {
        agent: find(conn, id)?,
        token,
    })
}

pub fn set_status(
    conn: &Connection,
    index: &TokenIndex,
    id: &str,
    status: AgentStatus,
) -> Result<AgentRecord, String> {
    let agent = find(conn, id)?;
    if status == AgentStatus::Active {
        ensure_client_free(conn, agent.client, Some(id))?;
    }
    store::set_status(conn, id, status)?;
    // If the reload fails the entry is left disabled in memory (fails closed).
    index.reload_after_change(conn, id, Revoke::Disable)?;
    find(conn, id)
}

pub fn get_token(keys: &dyn SecretStore, id: &str) -> Result<Option<String>, String> {
    keys.get(&account(id))
}
