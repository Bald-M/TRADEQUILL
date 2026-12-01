//! Local MCP service: Streamable HTTP on 127.0.0.1 with bearer-token auth,
//! Host/Origin checks and an audit row per tool call or rejection.

use super::registry::{hash_token, TokenIndex, TokenMatch};
use super::store;
use super::*;
use http_body_util::{combinators::BoxBody, BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::body::Incoming;
use hyper::{header, Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use rmcp::handler::server::tool::{Extension, ToolCallContext};
use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{tool, tool_handler, tool_router, ErrorData, RoleServer, ServerHandler};
use std::convert::Infallible;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_PORT: u16 = 47823;
const SETTINGS_FILE: &str = "agent-settings.json";
const MAX_REJECTED_BODY: usize = 64 * 1024;
const MAX_AUDIT_LABEL: usize = 64;
const UNKNOWN_TOOL: &str = "unknown";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSettings {
    pub port: u16,
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings { port: DEFAULT_PORT }
    }
}

fn validate_port(port: u16) -> Result<(), String> {
    if port < 1024 {
        return Err("端口需在 1024–65535 之间。".into());
    }
    Ok(())
}

pub fn load_settings(dir: &Path) -> Result<AgentSettings, String> {
    let settings: AgentSettings = match fs::read(dir.join(SETTINGS_FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "Agent 服务设置文件已损坏，请重新保存设置。".to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => AgentSettings::default(),
        Err(_) => return Err("无法读取 Agent 服务设置文件。".into()),
    };
    validate_port(settings.port).map_err(|_| "Agent 服务设置文件已损坏，请重新保存设置。")?;
    Ok(settings)
}

pub fn save_settings(dir: &Path, settings: AgentSettings) -> Result<AgentSettings, String> {
    validate_port(settings.port)?;
    fs::create_dir_all(dir).map_err(|_| "无法创建应用数据目录。")?;
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|_| "无法写入 Agent 服务设置。")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法写入 Agent 服务设置。")?;
    std::io::Write::write_all(&mut file, &bytes).map_err(|_| "无法写入 Agent 服务设置。")?;
    file.persist(dir.join(SETTINGS_FILE))
        .map_err(|_| "无法保存 Agent 服务设置。")?;
    Ok(settings)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ServiceState {
    Running { port: u16 },
    Stopped,
    Failed { port: u16, reason: String },
}

struct Running {
    cancel: CancellationToken,
    task: JoinHandle<()>,
}

/// Owns the MCP listener. `Send + Sync + Default` so Tauri can `manage` it.
#[derive(Default)]
pub struct AgentRuntime {
    index: Arc<TokenIndex>,
    running: tokio::sync::Mutex<Option<Running>>,
    state: Mutex<Option<ServiceState>>,
}

impl AgentRuntime {
    pub fn index(&self) -> &TokenIndex {
        &self.index
    }

    pub fn state(&self) -> ServiceState {
        self.state
            .lock()
            .ok()
            .and_then(|s| s.clone())
            .unwrap_or(ServiceState::Stopped)
    }

    fn set_state(&self, state: ServiceState) -> ServiceState {
        if let Ok(mut slot) = self.state.lock() {
            *slot = Some(state.clone());
        }
        state
    }

    /// Starts on the port saved in `agent-settings.json`.
    pub async fn start(&self, dir: PathBuf) -> ServiceState {
        let port = match load_settings(&dir) {
            Ok(settings) => settings.port,
            Err(reason) => {
                self.stop().await;
                return self.set_state(ServiceState::Failed {
                    port: DEFAULT_PORT,
                    reason,
                });
            }
        };
        self.start_on(dir, port).await
    }

    /// (Re)starts on `port`; `0` lets the OS pick one (tests).
    pub(super) async fn start_on(&self, dir: PathBuf, port: u16) -> ServiceState {
        let mut running = self.running.lock().await;
        shutdown(running.take()).await;
        let index = self.index.clone();
        let reload_dir = dir.clone();
        let reloaded =
            tokio::task::spawn_blocking(move || index.reload(&store::open(&reload_dir)?))
                .await
                .unwrap_or_else(|_| Err("无法加载 Agent 令牌。".into()));
        if let Err(reason) = reloaded {
            return self.set_state(ServiceState::Failed { port, reason });
        }
        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => listener,
            Err(e) => {
                let reason = if e.kind() == std::io::ErrorKind::AddrInUse {
                    format!("端口 {port} 被占用，MCP 服务未启动。")
                } else {
                    format!("无法监听端口 {port}，MCP 服务未启动。")
                };
                return self.set_state(ServiceState::Failed { port, reason });
            }
        };
        let port = match listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(_) => {
                let reason = "无法读取 MCP 服务端口。".to_string();
                return self.set_state(ServiceState::Failed { port, reason });
            }
        };
        let cancel = CancellationToken::new();
        let gate = Gate::new(port, dir, self.index.clone(), cancel.child_token());
        let task = tokio::spawn(serve(listener, gate, cancel.clone()));
        *running = Some(Running { cancel, task });
        self.set_state(ServiceState::Running { port })
    }

    pub async fn stop(&self) -> ServiceState {
        let mut running = self.running.lock().await;
        shutdown(running.take()).await;
        self.set_state(ServiceState::Stopped)
    }
}

async fn shutdown(running: Option<Running>) {
    if let Some(running) = running {
        running.cancel.cancel();
        let _ = running.task.await;
    }
}

/// Accept loop. Returns (dropping the listener) once `cancel` fires;
/// open connections are dropped as well.
async fn serve(listener: tokio::net::TcpListener, gate: Gate, cancel: CancellationToken) {
    loop {
        let stream = tokio::select! {
            _ = cancel.cancelled() => return,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => stream,
                Err(_) => {
                    // Persistent errors (e.g. out of descriptors) must not spin.
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
        };
        let gate = gate.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |req: Request<Incoming>| {
                let gate = gate.clone();
                async move { Ok::<_, Infallible>(gate.handle(req).await) }
            });
            let builder = auto::Builder::new(TokioExecutor::new());
            let conn = builder.serve_connection(TokioIo::new(stream), service);
            tokio::select! {
                _ = cancel.cancelled() => {}
                _ = conn => {}
            }
        });
    }
}

type HttpResponse = Response<BoxBody<Bytes, Infallible>>;

/// Caller identity attached to the HTTP request after auth; rmcp hands the
/// request `Parts` (with this extension) to the tool handler.
#[derive(Clone)]
struct Caller(String);

#[derive(Clone)]
struct Gate {
    port: u16,
    dir: Arc<PathBuf>,
    index: Arc<TokenIndex>,
    mcp: StreamableHttpService<McpHandler, LocalSessionManager>,
}

struct Denied {
    status: StatusCode,
    reason: &'static str,
    agent_id: Option<String>,
}

impl Gate {
    fn new(port: u16, dir: PathBuf, index: Arc<TokenIndex>, cancel: CancellationToken) -> Self {
        let dir = Arc::new(dir);
        let handler_dir = dir.clone();
        let mcp = StreamableHttpService::new(
            move || Ok(McpHandler::new(handler_dir.clone())),
            Arc::new(LocalSessionManager::default()),
            StreamableHttpServerConfig::default().with_cancellation_token(cancel),
        );
        Gate {
            port,
            dir,
            index,
            mcp,
        }
    }

    async fn handle(&self, mut req: Request<Incoming>) -> HttpResponse {
        let started = Instant::now();
        let authorized = match self.authorize(&req) {
            Ok((agent_id, token_hash)) => self.confirm(agent_id, token_hash).await,
            Err(denied) => Err(denied),
        };
        match authorized {
            Ok(agent_id) => {
                if req.uri().path() != "/mcp" {
                    return text(StatusCode::NOT_FOUND, "未找到。");
                }
                req.extensions_mut().insert(Caller(agent_id));
                self.mcp.handle(req).await
            }
            Err(denied) => {
                // Foreign-origin requests may come from any web page: never
                // read their body.
                let tool = if denied.reason == "来源不允许" {
                    UNKNOWN_TOOL.to_string()
                } else {
                    rejected_tool(req.into_body()).await
                };
                let entry = AuditEntry {
                    agent_id: denied.agent_id,
                    tool,
                    result: AuditResult::Denied,
                    reason: Some(denied.reason),
                    duration_ms: started.elapsed().as_millis() as u64,
                };
                record(self.dir.clone(), entry, None).await;
                let mut resp = text(denied.status, denied_text(denied.reason));
                if denied.status == StatusCode::UNAUTHORIZED {
                    resp.headers_mut().insert(
                        header::WWW_AUTHENTICATE,
                        header::HeaderValue::from_static("Bearer"),
                    );
                }
                resp
            }
        }
    }

    /// Re-checks an index hit against the database row: another instance
    /// (or a failed reload) may have disabled the agent or replaced its
    /// token. On a mismatch the index is reloaded and the request denied.
    async fn confirm(&self, agent_id: String, token_hash: String) -> Result<String, Denied> {
        let dir = self.dir.clone();
        let index = self.index.clone();
        tokio::task::spawn_blocking(move || {
            let conn = store::open(&dir).map_err(|_| unavailable())?;
            let row = store::agent_auth(&conn, &agent_id).map_err(|_| unavailable())?;
            let verdict = match row {
                Some((status, hash))
                    if bool::from(hash.as_bytes().ct_eq(token_hash.as_bytes())) =>
                {
                    match status {
                        AgentStatus::Active => return Ok(agent_id),
                        AgentStatus::Disabled => {
                            denied(StatusCode::FORBIDDEN, "Agent 已停用", Some(agent_id))
                        }
                    }
                }
                _ => denied(StatusCode::UNAUTHORIZED, "令牌无效", None),
            };
            let _ = index.reload(&conn);
            Err(verdict)
        })
        .await
        .unwrap_or_else(|_| Err(unavailable()))
    }

    /// Host → Origin → Bearer → agent status in the index. Returns the
    /// agent id and the presented token's hash.
    fn authorize(&self, req: &Request<Incoming>) -> Result<(String, String), Denied> {
        let local = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        // A Host header, when present, is the only source: an unparsable
        // one is denied rather than replaced by the URI authority.
        let host = match req.headers().get(header::HOST) {
            Some(v) => v.to_str().ok(),
            None => req.uri().authority().map(|a| a.as_str()),
        };
        let origin_ok = match req.headers().get(header::ORIGIN) {
            None => true,
            Some(v) => v
                .to_str()
                .is_ok_and(|o| local.iter().any(|l| o == format!("http://{l}"))),
        };
        if !host.is_some_and(|h| local.iter().any(|l| l == h)) || !origin_ok {
            return Err(denied(StatusCode::FORBIDDEN, "来源不允许", None));
        }
        let token = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(bearer)
            .ok_or_else(|| denied(StatusCode::UNAUTHORIZED, "缺少令牌", None))?;
        match self.index.identify(token) {
            TokenMatch::Active(id) => Ok((id, hash_token(token))),
            TokenMatch::Disabled(id) => {
                Err(denied(StatusCode::FORBIDDEN, "Agent 已停用", Some(id)))
            }
            TokenMatch::Unknown => Err(denied(StatusCode::UNAUTHORIZED, "令牌无效", None)),
        }
    }
}

fn denied(status: StatusCode, reason: &'static str, agent_id: Option<String>) -> Denied {
    Denied {
        status,
        reason,
        agent_id,
    }
}

fn unavailable() -> Denied {
    denied(StatusCode::SERVICE_UNAVAILABLE, "无法核对 Agent 状态", None)
}

fn bearer(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

fn denied_text(reason: &str) -> &'static str {
    match reason {
        "缺少令牌" => "未授权：缺少令牌。",
        "令牌无效" => "未授权：令牌无效。",
        "Agent 已停用" => "禁止访问：Agent 已停用。",
        "无法核对 Agent 状态" => "服务暂不可用：无法核对 Agent 状态，请稍后重试。",
        _ => "禁止访问：来源不允许。",
    }
}

fn text(status: StatusCode, body: &'static str) -> HttpResponse {
    let mut resp = Response::new(Full::new(Bytes::from_static(body.as_bytes())).boxed());
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    resp
}

/// Audit label for a rejected request: the tool name for `tools/call`,
/// otherwise the JSON-RPC method (both via `audit_label`), else "unknown".
async fn rejected_tool(body: Incoming) -> String {
    let collected = tokio::time::timeout(
        Duration::from_secs(2),
        Limited::new(body, MAX_REJECTED_BODY).collect(),
    )
    .await;
    let Ok(Ok(collected)) = collected else {
        return UNKNOWN_TOOL.into();
    };
    let Ok(msg) = serde_json::from_slice::<serde_json::Value>(&collected.to_bytes()) else {
        return UNKNOWN_TOOL.into();
    };
    let method = msg.get("method").and_then(|m| m.as_str());
    let name = msg.pointer("/params/name").and_then(|n| n.as_str());
    match (method, name) {
        (Some("tools/call"), Some(name)) => audit_label(name),
        (Some(method), _) => audit_label(method),
        _ => UNKNOWN_TOOL.into(),
    }
}

/// Caller-chosen names reach the audit table only if short and
/// identifier-like (`[A-Za-z0-9_./-]{1,64}`); anything else is "unknown".
fn audit_label(name: &str) -> String {
    let ok = !name.is_empty()
        && name.len() <= MAX_AUDIT_LABEL
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'));
    if ok {
        name.to_string()
    } else {
        UNKNOWN_TOOL.into()
    }
}

/// Appends an audit row (and touches `last_call_at` for `touch`) off the
/// async runtime. Failures are swallowed: audit must not break the call.
async fn record(dir: Arc<PathBuf>, entry: AuditEntry, touch: Option<String>) {
    let _ = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let conn = store::open(&dir)?;
        store::append_audit(&conn, &entry)?;
        if let Some(id) = touch {
            store::touch_last_call(&conn, &id)?;
        }
        Ok(())
    })
    .await;
}

#[derive(Clone)]
struct McpHandler {
    dir: Arc<PathBuf>,
}

fn caller_of(parts: &http::request::Parts) -> Option<String> {
    parts.extensions.get::<Caller>().map(|c| c.0.clone())
}

#[tool_router]
impl McpHandler {
    fn new(dir: Arc<PathBuf>) -> Self {
        McpHandler { dir }
    }

    #[tool(description = "返回当前接入的 Agent 名称、客户端、平台、权限和 TradeQuill 版本。")]
    async fn whoami(
        &self,
        Extension(parts): Extension<http::request::Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        let id =
            caller_of(&parts).ok_or_else(|| ErrorData::internal_error("缺少调用方身份。", None))?;
        let dir = self.dir.clone();
        let agent = tokio::task::spawn_blocking(move || {
            store::list_agents(&store::open(&dir)?)?
                .into_iter()
                .find(|a| a.id == id)
                .ok_or_else(|| "找不到该 Agent。".to_string())
        })
        .await
        .unwrap_or_else(|_| Err("读取 Agent 信息失败。".into()));
        let agent = match agent {
            Ok(agent) => agent,
            Err(message) => return Ok(CallToolResult::error(vec![ContentBlock::text(message)])),
        };
        let body = serde_json::json!({
            "name": agent.name,
            "client": agent.client,
            "platform": agent.platform,
            "permission": agent.permission,
            "server": format!("TradeQuill {}", env!("CARGO_PKG_VERSION")),
        });
        Ok(CallToolResult::success(vec![ContentBlock::text(
            body.to_string(),
        )]))
    }
}

#[tool_handler(name = "TradeQuill")]
impl ServerHandler for McpHandler {
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let started = Instant::now();
        let tool = audit_label(&request.name);
        let agent_id = context
            .extensions
            .get::<http::request::Parts>()
            .and_then(caller_of);
        let outcome = Self::tool_router()
            .call(ToolCallContext::new(self, request, context))
            .await;
        let ok = match &outcome {
            Ok(CallToolResponse::Complete(result)) => result.is_error != Some(true),
            Ok(_) => true,
            Err(_) => false,
        };
        let entry = AuditEntry {
            agent_id: agent_id.clone(),
            tool,
            result: if ok {
                AuditResult::Ok
            } else {
                AuditResult::Error
            },
            reason: None,
            duration_ms: started.elapsed().as_millis() as u64,
        };
        record(self.dir.clone(), entry, agent_id.filter(|_| ok)).await;
        outcome
    }
}
