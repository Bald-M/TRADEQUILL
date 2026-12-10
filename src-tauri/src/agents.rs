//! Local agent access: records of external agents and their append-only
//! audit trail, kept in a separate SQLite file (`agent-access.sqlite3`).

use serde::{Deserialize, Serialize};

pub mod probe;
pub mod registry;
pub mod server;
pub mod store;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Client {
    ClaudeCode,
    Codex,
    Dsh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    Read,
    ReadSubmit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentStatus {
    Active,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    Macos,
    Windows,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Macos
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuditResult {
    Ok,
    Denied,
    Error,
}

macro_rules! text_enum {
    ($t:ty { $($v:path => $s:literal),+ $(,)? }) => {
        impl $t {
            pub(crate) fn as_str(self) -> &'static str {
                match self { $($v => $s),+ }
            }
            pub(crate) fn parse(value: &str) -> Option<Self> {
                match value { $($s => Some($v),)+ _ => None }
            }
        }
    };
}

text_enum!(Client {
    Client::ClaudeCode => "claude-code",
    Client::Codex => "codex",
    Client::Dsh => "dsh",
});
text_enum!(Permission {
    Permission::Read => "read",
    Permission::ReadSubmit => "read-submit",
});
text_enum!(AgentStatus {
    AgentStatus::Active => "active",
    AgentStatus::Disabled => "disabled",
});
text_enum!(Platform {
    Platform::Macos => "macos",
    Platform::Windows => "windows",
});
text_enum!(AuditResult {
    AuditResult::Ok => "ok",
    AuditResult::Denied => "denied",
    AuditResult::Error => "error",
});

/// Agent record shown to the UI; never carries the token hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRecord {
    pub id: String,
    pub name: String,
    pub client: Client,
    pub platform: Platform,
    pub permission: Permission,
    pub status: AgentStatus,
    pub last_call_at: Option<String>,
    pub created_at: String,
}

pub struct NewAgentRow {
    pub id: String,
    pub name: String,
    pub client: Client,
    pub platform: Platform,
    pub permission: Permission,
    pub token_ref: String,
    pub token_hash: String,
}

pub struct AuditEntry {
    pub agent_id: Option<String>,
    pub tool: String,
    pub result: AuditResult,
    pub reason: Option<&'static str>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRecord {
    pub at: String,
    pub agent_name: Option<String>,
    pub tool: String,
    pub result: AuditResult,
    pub reason: Option<String>,
    pub duration_ms: u64,
}

/// Everything the settings page needs in one call.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentOverview {
    pub service: server::ServiceState,
    pub port: u16,
    pub platform: Platform,
    pub agents: Vec<AgentRecord>,
    pub audit: Vec<AuditRecord>,
}

#[cfg(test)]
mod tests;
