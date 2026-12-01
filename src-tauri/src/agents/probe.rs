//! Self-test: connect to the local MCP service as a real client and call
//! `whoami` with a given agent token.

use std::time::{Duration, Instant};

use reqwest::redirect::Policy;
use rmcp::{
    model::CallToolRequestParams,
    transport::{
        streamable_http_client::StreamableHttpClientTransportConfig, StreamableHttpClientTransport,
    },
    ServiceExt,
};
use serde::{Deserialize, Serialize};

use super::Permission;

const NOT_RUNNING: &str = "MCP 服务未启动。";
const TOKEN_MISMATCH: &str = "令牌不匹配，请重置令牌后更新环境变量。";
const DISABLED: &str = "该 Agent 已停用。";
const TIMEOUT: &str = "连接超时。";
const FAILED: &str = "测试连接失败，请检查 MCP 服务状态。";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeReport {
    pub name: String,
    pub permission: Permission,
    pub elapsed_ms: u64,
}

#[derive(Deserialize)]
struct Who {
    name: String,
    permission: Permission,
}

pub async fn run(port: u16, token: String) -> Result<ProbeReport, String> {
    let started = Instant::now();
    let who = tokio::time::timeout(Duration::from_secs(30), call_whoami(port, &token))
        .await
        .map_err(|_| TIMEOUT.to_string())??;
    Ok(ProbeReport {
        name: who.name,
        permission: who.permission,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| FAILED.to_string())
}

async fn call_whoami(port: u16, token: &str) -> Result<Who, String> {
    let url = format!("http://127.0.0.1:{port}/mcp");
    let mut config = StreamableHttpClientTransportConfig::with_uri(url.as_str());
    config.auth_header = Some(token.to_string());
    let transport = StreamableHttpClientTransport::with_client(http_client()?, config);
    let client = match ().serve(transport).await {
        Ok(client) => client,
        // rmcp keeps no structured status for every rejection, so ask the
        // service directly why it refused.
        Err(_) => return Err(classify(&url, token).await),
    };
    let result = client.call_tool(CallToolRequestParams::new("whoami")).await;
    let _ = client.cancel().await;
    let result = result.map_err(|_| FAILED.to_string())?;
    if result.is_error == Some(true) {
        return Err(FAILED.into());
    }
    let text = result
        .content
        .iter()
        .find_map(|c| c.as_text())
        .map(|t| t.text.as_str())
        .ok_or_else(|| FAILED.to_string())?;
    serde_json::from_str(text).map_err(|_| FAILED.to_string())
}

/// Map the HTTP status of a plain request to a user-facing reason.
async fn classify(url: &str, token: &str) -> String {
    let Ok(client) = http_client() else {
        return FAILED.into();
    };
    match client.get(url).bearer_auth(token).send().await {
        Ok(resp) => match resp.status().as_u16() {
            401 => TOKEN_MISMATCH,
            403 => DISABLED,
            _ => FAILED,
        },
        Err(e) if e.is_connect() => NOT_RUNNING,
        Err(_) => FAILED,
    }
    .into()
}
