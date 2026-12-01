use super::*;
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    sync::{mpsc, Arc, Mutex},
    thread,
};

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

fn openai_settings(base_url: &str) -> AiSettings {
    AiSettings {
        enabled: true,
        provider: Provider::OpenaiCompatible,
        model: "local-model".into(),
        base_url: base_url.into(),
    }
}

/// Serves one canned HTTP response on loopback and returns the raw request it received.
fn serve_once(response: String) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/v1",
        listener.local_addr().unwrap().port()
    );
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let read = stream.read(&mut buffer).unwrap();
            request.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&request);
            if let Some(split) = text.find("\r\n\r\n") {
                let length = text
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if request.len() >= split + 4 + length {
                    break;
                }
            }
            if read == 0 {
                break;
            }
        }
        let _ = stream.write_all(response.as_bytes());
        String::from_utf8_lossy(&request).into_owned()
    });
    (url, handle)
}

fn ready(plan: TestPlan) -> std::future::Ready<Result<TestPlan, String>> {
    std::future::ready(Ok(plan))
}

fn http(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn defaults_to_disabled_and_persists_normalized_settings() {
    let dir = tempfile::tempdir().unwrap();
    let initial = load_settings(dir.path()).unwrap();
    assert!(!initial.enabled);
    assert_eq!(initial.model, DEFAULT_ANTHROPIC_MODEL);

    let saved = save_settings(
        dir.path(),
        AiSettings {
            model: "  qwen3  ".into(),
            base_url: " http://localhost:11434/v1/ ".into(),
            ..openai_settings("")
        },
    )
    .unwrap();
    assert_eq!(saved.model, "qwen3");
    assert_eq!(saved.base_url, "http://localhost:11434/v1");
    assert_eq!(load_settings(dir.path()).unwrap(), saved);

    let file = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
    assert!(!file.to_lowercase().contains("key"));
}

#[test]
fn rejects_unsafe_or_invalid_endpoints() {
    for (url, expected) in [
        ("", "请填写接口地址"),
        ("http://api.example.com/v1", "https"),
        ("http://192.168.1.10:11434/v1", "https"),
        ("file:///etc/passwd", "http(s)"),
        ("https://user:pass@api.example.com/v1", "用户名或密码"),
        ("https://api.example.com/v1?key=x", "查询参数"),
        ("not a url", "格式无效"),
    ] {
        let error = normalize(openai_settings(url)).unwrap_err();
        assert!(error.contains(expected), "{url}: {error}");
    }
    assert_eq!(
        parse_endpoint("http://127.0.0.1:1234/v1").unwrap(),
        ("http://127.0.0.1:1234/v1".into(), true)
    );
    assert_eq!(
        parse_endpoint("http://[::1]:8080").unwrap(),
        ("http://[::1]:8080".into(), true)
    );
    assert_eq!(
        parse_endpoint("https://api.example.com/v1").unwrap(),
        ("https://api.example.com/v1".into(), false)
    );
    assert!(normalize(AiSettings {
        model: " ".into(),
        ..AiSettings::default()
    })
    .is_err());
}

#[test]
fn credentials_are_validated_kept_out_of_status_and_clearable() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::default();
    let runtime = AiRuntime::default();
    assert!(set_credential(&store, Provider::Anthropic, "").is_err());
    assert!(set_credential(&store, Provider::Anthropic, "sk ant").is_err());
    set_credential(&store, Provider::Anthropic, " sk-ant-secret ").unwrap();
    assert_eq!(
        store.get("anthropic").unwrap().as_deref(),
        Some("sk-ant-secret")
    );

    let current = status(dir.path(), &store, runtime.is_running());
    assert!(current.credential_stored);
    assert_eq!(current.processing, Processing::Remote);
    assert!(!serde_json::to_string(&current)
        .unwrap()
        .contains("sk-ant-secret"));

    clear_credential(&store, Provider::Anthropic).unwrap();
    assert!(!status(dir.path(), &store, runtime.is_running()).credential_stored);
}

#[test]
fn disabled_or_missing_credentials_never_plan_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::default();
    assert!(plan_test(dir.path(), &store)
        .unwrap_err()
        .contains("未启用"));

    save_settings(
        dir.path(),
        AiSettings {
            enabled: true,
            ..AiSettings::default()
        },
    )
    .unwrap();
    assert!(plan_test(dir.path(), &store)
        .unwrap_err()
        .contains("API Key"));

    // A local OpenAI-compatible server may run without a key; a remote one may not.
    save_settings(dir.path(), openai_settings("http://localhost:11434/v1")).unwrap();
    assert!(plan_test(dir.path(), &store).unwrap().key.is_none());
    save_settings(dir.path(), openai_settings("https://api.example.com/v1")).unwrap();
    assert!(plan_test(dir.path(), &store).is_err());
}

#[test]
fn classifies_errors_without_leaking_the_key() {
    let key = "sk-very-secret-value";
    let body = format!(r#"{{"error":{{"message":"invalid x-api-key {key}"}}}}"#);
    let message = classify_status(401, &body, Some(key));
    assert!(message.contains("凭据无效"));
    assert!(!message.contains(key));
    assert!(message.contains("[已隐藏]"));
    assert!(classify_status(404, "", None).contains("模型或接口地址不存在"));
    assert!(classify_status(429, "", None).contains("额度"));
    assert!(classify_status(529, "", None).contains("过载"));
    assert!(classify_status(503, "<html>", None).contains("HTTP 503"));
}

#[test]
fn test_request_sends_only_the_synthetic_prompt_and_reports_usage() {
    let (url, server) = serve_once(http(
        "200 OK",
        r#"{"model":"served-model","choices":[{"message":{"content":"OK"}}],"usage":{"prompt_tokens":12,"completion_tokens":1}}"#,
    ));
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::default();
    store.set("openai-compatible", "local-secret").unwrap();
    save_settings(dir.path(), openai_settings(&url)).unwrap();

    let runtime = AiRuntime::default();
    let plan = plan_test(dir.path(), &store).unwrap();
    let report = tauri::async_runtime::block_on(run_test(&runtime, ready(plan))).unwrap();
    let request = server.join().unwrap();

    assert!(request.starts_with("POST /v1/chat/completions"));
    assert!(request.contains("authorization: Bearer local-secret"));
    assert!(request.contains(TEST_PROMPT));
    assert!(request.contains(r#""max_tokens":64"#));
    assert_eq!(report.processing, Processing::Local);
    assert_eq!(report.reported_model.as_deref(), Some("served-model"));
    assert_eq!(report.input_tokens, Some(12));
    assert_eq!(report.output_tokens, Some(1));
    assert!(!runtime.is_running());
}

#[test]
fn redirects_are_not_followed_and_bad_payloads_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::default();
    let runtime = AiRuntime::default();

    let (url, server) = serve_once(
        "HTTP/1.1 307 Temporary Redirect\r\nlocation: https://evil.example/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            .into(),
    );
    save_settings(dir.path(), openai_settings(&url)).unwrap();
    let error = tauri::async_runtime::block_on(run_test(
        &runtime,
        ready(plan_test(dir.path(), &store).unwrap()),
    ))
    .unwrap_err();
    server.join().unwrap();
    assert!(error.contains("重定向"), "{error}");

    let (url, server) = serve_once(http("200 OK", r#"{"hello":"world"}"#));
    save_settings(dir.path(), openai_settings(&url)).unwrap();
    let error = tauri::async_runtime::block_on(run_test(
        &runtime,
        ready(plan_test(dir.path(), &store).unwrap()),
    ))
    .unwrap_err();
    server.join().unwrap();
    assert!(error.contains("不是有效的模型响应"), "{error}");
}

#[test]
fn oversized_responses_are_cut_off() {
    let body = format!(
        r#"{{"choices":[],"pad":"{}"}}"#,
        "x".repeat(MAX_RESPONSE_BYTES)
    );
    let (url, server) = serve_once(http("200 OK", &body));
    let dir = tempfile::tempdir().unwrap();
    save_settings(dir.path(), openai_settings(&url)).unwrap();
    let error = tauri::async_runtime::block_on(run_test(
        &AiRuntime::default(),
        ready(plan_test(dir.path(), &MemoryStore::default()).unwrap()),
    ))
    .unwrap_err();
    let _ = server.join();
    assert!(error.contains("大小上限"), "{error}");
}

#[test]
fn only_one_test_runs_and_cancel_stops_it() {
    // Every wait is bounded so a slow runner fails with a message instead of hanging CI.
    const WAIT: Duration = Duration::from_secs(10);
    // A listener that accepts but never answers keeps the request in flight until released.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/v1",
        listener.local_addr().unwrap().port()
    );
    let (accepted_tx, accepted_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let hold = thread::spawn(move || {
        let connection = listener.accept();
        accepted_tx.send(()).unwrap();
        let _ = release_rx.recv_timeout(Duration::from_secs(60));
        drop(connection);
    });
    let dir = tempfile::tempdir().unwrap();
    save_settings(dir.path(), openai_settings(&url)).unwrap();
    let runtime = Arc::new(AiRuntime::default());
    let plan = plan_test(dir.path(), &MemoryStore::default()).unwrap();

    let task = {
        let runtime = runtime.clone();
        tauri::async_runtime::spawn(async move { run_test(&runtime, ready(plan)).await })
    };
    // The slot is claimed before connecting, so once the server holds the request the run
    // is in flight and cannot finish on its own.
    accepted_rx
        .recv_timeout(WAIT)
        .expect("connection test never reached the holding server");
    assert!(runtime.is_running());
    let second = plan_test(dir.path(), &MemoryStore::default()).unwrap();
    let busy = tauri::async_runtime::block_on(run_test(&runtime, ready(second))).unwrap_err();
    assert!(busy.contains("已有连接测试"));

    assert!(runtime.cancel());
    let error = tauri::async_runtime::block_on(async { tokio::time::timeout(WAIT, task).await })
        .expect("cancelled connection test did not stop")
        .unwrap()
        .unwrap_err();
    assert!(error.contains("已取消"));
    assert!(error.contains("无法撤回"));
    assert!(!runtime.is_running());
    assert!(!runtime.cancel());
    let _ = release_tx.send(());
    hold.join().unwrap();
}

#[test]
fn anthropic_request_uses_messages_api_headers() {
    let (url, server) = serve_once(http(
        "200 OK",
        r#"{"model":"claude-opus-5-5","content":[{"type":"text","text":"OK"}],"usage":{"input_tokens":20,"output_tokens":3}}"#,
    ));
    let plan = TestPlan {
        provider: Provider::Anthropic,
        endpoint: url.trim_end_matches("/v1").to_string(),
        processing: Processing::Remote,
        model: DEFAULT_ANTHROPIC_MODEL.into(),
        key: Some("sk-ant-test".into()),
    };
    let report =
        tauri::async_runtime::block_on(run_test(&AiRuntime::default(), ready(plan))).unwrap();
    let request = server.join().unwrap();
    assert!(request.starts_with("POST /v1/messages"));
    assert!(request.contains("x-api-key: sk-ant-test"));
    assert!(request.contains(&format!("anthropic-version: {ANTHROPIC_VERSION}")));
    assert!(!request.to_lowercase().contains("authorization"));
    assert!(request.contains(TEST_PROMPT));
    assert_eq!(report.input_tokens, Some(20));
    assert_eq!(report.output_tokens, Some(3));
}

#[test]
fn redaction_covers_keys_crossing_the_length_cut() {
    let key = "sk-crossing-the-boundary-0123456789";
    let body = format!(
        r#"{{"error":{{"message":"{} {key} tail"}}}}"#,
        "x".repeat(185)
    );
    let message = classify_status(401, &body, Some(key));
    assert!(!message.contains("sk-crossing"), "{message}");
    assert!(message.contains("[已隐藏]"));
}

#[test]
fn debug_output_hides_the_key() {
    let plan = TestPlan {
        provider: Provider::Anthropic,
        endpoint: ANTHROPIC_ENDPOINT.into(),
        processing: Processing::Remote,
        model: "m".into(),
        key: Some("sk-debug-secret".into()),
    };
    assert!(!format!("{plan:?}").contains("sk-debug-secret"));
}

#[test]
fn disabling_skips_endpoint_validation_and_corrupt_file_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let saved = save_settings(
        dir.path(),
        AiSettings {
            enabled: false,
            ..openai_settings("http://not-allowed.example/v1")
        },
    )
    .unwrap();
    assert!(!saved.enabled);
    assert!(plan_test(dir.path(), &MemoryStore::default())
        .unwrap_err()
        .contains("未启用"));

    fs::write(dir.path().join(SETTINGS_FILE), b"{broken").unwrap();
    let current = status(dir.path(), &MemoryStore::default(), false);
    assert!(current.settings_error.unwrap().contains("已损坏"));
    assert!(!current.settings.enabled);
}

#[test]
fn a_new_test_started_right_after_cancel_is_not_cancelled() {
    let runtime = AiRuntime::default();
    let (first, _first_rx) = runtime.begin().unwrap();
    assert!(runtime.cancel());
    let (_second, mut second_rx) = runtime.begin().unwrap();
    // The cancelled run finishing late must not clear the newer run.
    runtime.finish(first);
    assert!(runtime.is_running());
    assert!(second_rx.try_recv().is_err());
    assert!(runtime.cancel());
}

/// Touches the real OS credential store; run manually with `cargo test -- --ignored`.
#[test]
#[ignore]
fn system_keychain_round_trip() {
    let store = KeyringStore;
    let account = "selftest";
    store.delete(account).unwrap();
    assert_eq!(store.get(account).unwrap(), None);
    store.set(account, "tq-selftest-value").unwrap();
    assert_eq!(
        store.get(account).unwrap().as_deref(),
        Some("tq-selftest-value")
    );
    store.delete(account).unwrap();
    assert_eq!(store.get(account).unwrap(), None);
}
