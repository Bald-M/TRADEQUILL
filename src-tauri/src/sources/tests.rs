use super::*;
use http_body_util::{combinators::BoxBody, BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{tool, tool_handler, tool_router, ErrorData, RoleServer, ServerHandler};
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const KEY: &str = "ss-test-secret-123";

#[derive(Default)]
struct MemoryStore(Mutex<HashMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, value: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(account.into(), value.into());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

fn stored() -> MemoryStore {
    let store = MemoryStore::default();
    set_credential(&store, KEY).unwrap();
    store
}

#[derive(Clone, Copy)]
enum Mode {
    Normal,
    Unauthorized,
    ServerErrorEchoingKey,
}

#[derive(Default)]
struct Counts {
    requests: AtomicUsize,
    calls: AtomicUsize,
}

#[derive(Clone)]
struct Fake {
    counts: Arc<Counts>,
}

#[tool_router]
impl Fake {
    #[tool(description = "first")]
    async fn alpha(&self) -> Result<CallToolResult, ErrorData> {
        Ok(CallToolResult::success(vec![]))
    }

    #[tool(description = "second")]
    async fn beta(&self) -> Result<CallToolResult, ErrorData> {
        Ok(CallToolResult::success(vec![]))
    }
}

#[tool_handler(name = "FakeSellerSprite")]
impl ServerHandler for Fake {
    async fn call_tool(
        &self,
        _request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        self.counts.calls.fetch_add(1, Ordering::SeqCst);
        Ok(CallToolResponse::Complete(CallToolResult::success(vec![])))
    }
}

type HttpResponse = Response<BoxBody<Bytes, Infallible>>;

fn plain(status: StatusCode, body: String) -> HttpResponse {
    let mut resp = Response::new(Full::new(Bytes::from(body)).boxed());
    *resp.status_mut() = status;
    resp
}

async fn fake_server(mode: Mode) -> (String, Arc<Counts>) {
    let counts = Arc::new(Counts::default());
    let handler = Fake {
        counts: counts.clone(),
    };
    let mcp = StreamableHttpService::new(
        move || Ok(handler.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/mcp", listener.local_addr().unwrap());
    let seen = counts.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let mcp = mcp.clone();
            let seen = seen.clone();
            tokio::spawn(async move {
                let service = hyper::service::service_fn(move |req: Request<Incoming>| {
                    let mcp = mcp.clone();
                    let seen = seen.clone();
                    async move {
                        seen.requests.fetch_add(1, Ordering::SeqCst);
                        let key = req
                            .headers()
                            .get("secret-key")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        let resp = match mode {
                            Mode::Unauthorized => plain(StatusCode::UNAUTHORIZED, "no".into()),
                            Mode::ServerErrorEchoingKey => plain(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                format!("boom, got key {key}"),
                            ),
                            Mode::Normal if key != KEY => {
                                plain(StatusCode::UNAUTHORIZED, "bad key".into())
                            }
                            Mode::Normal => mcp.handle(req).await,
                        };
                        Ok::<_, Infallible>(resp)
                    }
                });
                let _ = auto::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    (endpoint, counts)
}

#[tokio::test]
async fn lists_tools_without_calling_any() {
    let (endpoint, counts) = fake_server(Mode::Normal).await;
    let report = test(&stored(), &endpoint).await.unwrap();
    assert_eq!(report.tool_count, 2);
    assert_eq!(report.sample.len(), 2);
    assert_eq!(counts.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn wrong_key_is_classified() {
    let (endpoint, _) = fake_server(Mode::Unauthorized).await;
    let err = test(&stored(), &endpoint).await.unwrap_err();
    assert_eq!(err, "卖家精灵授权无效或已过期，请更新授权。");
}

#[tokio::test]
async fn error_text_hides_credential() {
    let (endpoint, _) = fake_server(Mode::ServerErrorEchoingKey).await;
    let err = test(&stored(), &endpoint).await.unwrap_err();
    assert!(!err.contains(KEY), "{err}");
    assert!(err.contains("不可用"), "{err}");
}

#[tokio::test]
async fn no_credential_sends_nothing() {
    let (endpoint, counts) = fake_server(Mode::Normal).await;
    let err = test(&MemoryStore::default(), &endpoint).await.unwrap_err();
    assert_eq!(err, "尚未保存卖家精灵授权，未发送任何请求。");
    assert_eq!(counts.requests.load(Ordering::SeqCst), 0);
}

#[test]
fn credential_validation_and_status() {
    let store = MemoryStore::default();
    assert!(!status(&store).credential_stored);
    assert!(set_credential(&store, "  ").is_err());
    assert!(set_credential(&store, "a\nb").is_err());
    assert!(set_credential(&store, &"x".repeat(513)).is_err());
    set_credential(&store, "  abc  ").unwrap();
    assert_eq!(store.get(ACCOUNT).unwrap().as_deref(), Some("abc"));
    assert!(status(&store).credential_stored);
    clear_credential(&store).unwrap();
    assert!(!status(&store).credential_stored);
}
