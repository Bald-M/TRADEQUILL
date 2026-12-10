//! SellerSprite data source: credential in the OS keychain, connection test
//! that only lists tools (never calls one).

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use http::{HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use rmcp::{
    transport::{
        streamable_http_client::StreamableHttpClientTransportConfig, StreamableHttpClientTransport,
    },
    ServiceExt,
};
use serde::Serialize;

use crate::ai::SecretStore;

pub const ENDPOINT: &str = "https://mcp.sellersprite.com/v2/mcp";
pub const SERVICE: &str = "com.tradequill.desktop.sources";
pub const ACCOUNT: &str = "sellersprite";
const HEADER: &str = "secret-key";
const SAMPLE_LEN: usize = 8;
const TEST_TIMEOUT: Duration = Duration::from_secs(30);
const NO_CREDENTIAL: &str = "尚未保存卖家精灵授权，未发送任何请求。";
const FAILED: &str = "卖家精灵连接测试失败，请检查网络和授权后重试。";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub credential_stored: bool,
    pub credential_error: Option<String>,
    pub endpoint: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsReport {
    pub tool_count: usize,
    pub sample: Vec<String>,
    pub elapsed_ms: u64,
}

pub fn status(store: &dyn SecretStore) -> SourceStatus {
    let (credential_stored, credential_error) = match store.get(ACCOUNT) {
        Ok(value) => (value.is_some(), None),
        Err(error) => (false, Some(error)),
    };
    SourceStatus {
        credential_stored,
        credential_error,
        endpoint: ENDPOINT,
    }
}

fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty()
        || key.len() > 512
        || !key.is_ascii()
        || key.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("卖家精灵授权为空、过长或包含无效字符。".into());
    }
    Ok(())
}

pub fn set_credential(store: &dyn SecretStore, key: &str) -> Result<(), String> {
    let key = key.trim();
    validate_key(key)?;
    store.set(ACCOUNT, key)
}

pub fn clear_credential(store: &dyn SecretStore) -> Result<(), String> {
    store.delete(ACCOUNT)
}

/// Connects, runs `initialize` and `tools/list`, nothing else: no tool is ever called.
pub async fn test(store: &dyn SecretStore, endpoint: &str) -> Result<ToolsReport, String> {
    let key = store.get(ACCOUNT)?.ok_or(NO_CREDENTIAL)?;
    validate_key(&key)?;
    let started = Instant::now();
    let names = tokio::time::timeout(TEST_TIMEOUT, list_tools(endpoint, &key))
        .await
        .map_err(|_| "卖家精灵连接超时，请检查网络后重试。".to_string())??;
    Ok(ToolsReport {
        tool_count: names.len(),
        sample: names.into_iter().take(SAMPLE_LEN).collect(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(TEST_TIMEOUT)
        .build()
        .map_err(|_| FAILED.to_string())
}

async fn list_tools(endpoint: &str, key: &str) -> Result<Vec<String>, String> {
    let mut value = HeaderValue::from_str(key).map_err(|_| FAILED.to_string())?;
    value.set_sensitive(true);
    let headers = HashMap::from([(HeaderName::from_static(HEADER), value)]);
    let config = StreamableHttpClientTransportConfig::with_uri(endpoint).custom_headers(headers);
    let transport = StreamableHttpClientTransport::with_client(http_client()?, config);
    let client = match ().serve(transport).await {
        Ok(client) => client,
        // rmcp does not expose the HTTP status of every rejection, so ask
        // the service directly why it refused (a GET, never a tool call).
        Err(_) => return Err(classify(endpoint, key).await),
    };
    let tools = client.list_all_tools().await;
    let _ = client.cancel().await;
    let tools = tools.map_err(|_| FAILED.to_string())?;
    Ok(tools.into_iter().map(|t| t.name.to_string()).collect())
}

/// Map the HTTP status of a plain request to a fixed user-facing reason.
/// Response bodies are never read, so an echoed credential cannot leak.
async fn classify(endpoint: &str, key: &str) -> String {
    let Ok(client) = http_client() else {
        return FAILED.into();
    };
    let Ok(mut value) = HeaderValue::from_str(key) else {
        return FAILED.into();
    };
    value.set_sensitive(true);
    match client.get(endpoint).header(HEADER, value).send().await {
        Ok(resp) => match resp.status().as_u16() {
            401 | 403 => "卖家精灵授权无效或已过期，请更新授权。",
            429 => "卖家精灵额度已用完或请求过于频繁，请稍后重试。",
            500..=599 => "卖家精灵服务暂时不可用，请稍后重试。",
            _ => FAILED,
        },
        Err(e) if e.is_timeout() => "卖家精灵连接超时，请检查网络后重试。",
        Err(_) => "无法连接卖家精灵，请检查网络后重试。",
    }
    .into()
}

#[cfg(test)]
mod tests;
