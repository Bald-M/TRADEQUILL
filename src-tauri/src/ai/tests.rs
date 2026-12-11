use super::*;
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    sync::{mpsc, Arc, Mutex},
    thread,
};

#[derive(Default)]
pub(super) struct MemoryStore(Mutex<HashMap<String, String>>);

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

fn plan(provider: Provider, endpoint: &str) -> TestPlan {
    TestPlan {
        provider,
        endpoint: endpoint.into(),
        model: "test-model".into(),
        key: "sk-test-secret".into(),
    }
}

/// Serves one canned HTTP response on loopback and returns the raw request it received.
pub(super) fn serve_once(response: String) -> (String, thread::JoinHandle<String>) {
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

pub(super) fn http(status: &str, body: &str) -> String {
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
    assert_eq!(initial.provider, Provider::Anthropic);
    assert_eq!(initial.model, DEFAULT_ANTHROPIC_MODEL);

    let saved = save_settings(
        dir.path(),
        AiSettings {
            enabled: true,
            provider: Provider::Deepseek,
            model: "  deepseek-chat  ".into(),
        },
    )
    .unwrap();
    assert_eq!(saved.model, "deepseek-chat");
    assert_eq!(load_settings(dir.path()).unwrap(), saved);

    let file = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
    assert!(!file.to_lowercase().contains("key"));
    assert!(file.contains(r#""provider": "deepseek""#));

    assert!(normalize(AiSettings {
        model: " ".into(),
        ..AiSettings::default()
    })
    .unwrap_err()
    .contains("请选择模型"));
}

#[test]
fn legacy_openai_compatible_settings_open_as_openai() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join(SETTINGS_FILE),
        br#"{"enabled":true,"provider":"openai-compatible","model":"gpt-x","baseUrl":"https://relay.example/v1"}"#,
    )
    .unwrap();
    let settings = load_settings(dir.path()).unwrap();
    assert_eq!(settings.provider, Provider::Openai);
    assert_eq!(settings.model, "gpt-x");
    // The old custom URL is not kept: requests only go to the vendor's official endpoint.
    let saved = save_settings(dir.path(), settings).unwrap();
    let file = fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap();
    assert!(!file.contains("relay.example"));
    assert_eq!(saved.provider, Provider::Openai);
}

#[test]
fn each_vendor_keeps_its_own_credential_out_of_status() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::default();
    assert!(set_credential(&store, Provider::Anthropic, "").is_err());
    assert!(set_credential(&store, Provider::Anthropic, "sk ant").is_err());
    set_credential(&store, Provider::Anthropic, " sk-ant-secret ").unwrap();
    set_credential(&store, Provider::Deepseek, "sk-deepseek-secret").unwrap();
    assert_eq!(
        store.get("anthropic").unwrap().as_deref(),
        Some("sk-ant-secret")
    );

    let current = status(dir.path(), &store, false);
    let stored: Vec<_> = current
        .credentials
        .iter()
        .map(|c| (c.provider, c.stored))
        .collect();
    assert_eq!(
        stored,
        vec![
            (Provider::Deepseek, true),
            (Provider::Openai, false),
            (Provider::Anthropic, true),
        ]
    );
    let json = serde_json::to_string(&current).unwrap();
    assert!(!json.contains("sk-ant-secret") && !json.contains("sk-deepseek-secret"));

    store.set("openai-compatible", "sk-old-relay").unwrap();
    clear_credential(&store, Provider::Openai).unwrap();
    assert_eq!(store.get("openai-compatible").unwrap(), None);

    clear_credential(&store, Provider::Anthropic).unwrap();
    let after = status(dir.path(), &store, false);
    assert!(!after.credentials[2].stored);
    assert!(after.credentials[0].stored);
    assert!(model_list_key(&store, Provider::Openai)
        .unwrap_err()
        .contains("API Key"));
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
            provider: Provider::Openai,
            model: "gpt-x".into(),
        },
    )
    .unwrap();
    // A key saved for another vendor does not count.
    store.set("anthropic", "sk-ant").unwrap();
    assert!(plan_test(dir.path(), &store)
        .unwrap_err()
        .contains("API Key"));

    store.set("openai", "sk-openai").unwrap();
    let planned = plan_test(dir.path(), &store).unwrap();
    assert_eq!(planned.endpoint, OPENAI_ENDPOINT);
    assert_eq!(planned.key, "sk-openai");
}

#[test]
fn classifies_errors_without_leaking_the_key() {
    let key = "sk-very-secret-value";
    let body = format!(r#"{{"error":{{"message":"invalid x-api-key {key}"}}}}"#);
    let message = classify_status(401, &body, Some(key));
    assert!(message.contains("凭据无效"));
    assert!(!message.contains(key));
    assert!(message.contains("[已隐藏]"));
    assert!(classify_status(404, "", None).contains("模型不存在"));
    assert!(classify_status(429, "", None).contains("额度"));
    assert!(classify_status(529, "", None).contains("过载"));
    assert!(classify_status(503, "<html>", None).contains("HTTP 503"));
}

#[test]
fn openai_style_tests_send_only_the_synthetic_prompt_and_report_usage() {
    for (provider, limit_field) in [
        (Provider::Openai, r#""max_completion_tokens":64"#),
        (Provider::Deepseek, r#""max_tokens":64"#),
    ] {
        let (url, server) = serve_once(http(
            "200 OK",
            r#"{"model":"served-model","choices":[{"message":{"content":"OK"}}],"usage":{"prompt_tokens":12,"completion_tokens":1}}"#,
        ));
        let runtime = AiRuntime::default();
        let report =
            tauri::async_runtime::block_on(run_test(&runtime, ready(plan(provider, &url))))
                .unwrap();
        let request = server.join().unwrap();

        assert!(request.starts_with("POST /v1/chat/completions"));
        assert!(request.contains("authorization: Bearer sk-test-secret"));
        assert!(request.contains(TEST_PROMPT));
        assert!(request.contains(limit_field), "{provider:?}: {request}");
        assert_eq!(report.reported_model.as_deref(), Some("served-model"));
        assert_eq!(report.input_tokens, Some(12));
        assert_eq!(report.output_tokens, Some(1));
        assert!(!runtime.is_running());
    }
}

#[test]
fn redirects_are_not_followed_and_bad_payloads_are_rejected() {
    let runtime = AiRuntime::default();
    let (url, server) = serve_once(
        "HTTP/1.1 307 Temporary Redirect\r\nlocation: https://evil.example/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            .into(),
    );
    let error =
        tauri::async_runtime::block_on(run_test(&runtime, ready(plan(Provider::Openai, &url))))
            .unwrap_err();
    server.join().unwrap();
    assert!(error.contains("重定向"), "{error}");

    let (url, server) = serve_once(http("200 OK", r#"{"hello":"world"}"#));
    let error =
        tauri::async_runtime::block_on(run_test(&runtime, ready(plan(Provider::Openai, &url))))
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
    let error = tauri::async_runtime::block_on(run_test(
        &AiRuntime::default(),
        ready(plan(Provider::Deepseek, &url)),
    ))
    .unwrap_err();
    let _ = server.join();
    assert!(error.contains("大小上限"), "{error}");
}

#[test]
fn model_lists_use_vendor_auth_and_keep_only_chat_models() {
    let (url, server) = serve_once(http(
        "200 OK",
        r#"{"object":"list","data":[
            {"id":"gpt-old","created":100},
            {"id":"text-embedding-3-large","created":300},
            {"id":"gpt-new","created":200},
            {"id":"whisper-1","created":400},
            {"id":"gpt-3.5-turbo-instruct","created":500},
            {"id":"o3-pro","created":600},
            {"id":"gpt-new","created":200}
        ]}"#,
    ));
    let models =
        tauri::async_runtime::block_on(fetch_models(Provider::Openai, &url, "sk-test-secret"))
            .unwrap();
    let request = server.join().unwrap();
    assert!(request.starts_with("GET /v1/models "));
    assert!(request.contains("authorization: Bearer sk-test-secret"));
    let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["gpt-new", "gpt-old"]);

    let (url, server) = serve_once(http(
        "200 OK",
        r#"{"data":[{"id":"claude-opus-5-5","display_name":"Claude Opus 5.5","type":"model"},{"id":"claude-haiku-5-5","display_name":"Claude Haiku 5.5"}],"has_more":false}"#,
    ));
    let models = tauri::async_runtime::block_on(fetch_models(
        Provider::Anthropic,
        url.trim_end_matches("/v1"),
        "sk-ant-test",
    ))
    .unwrap();
    let request = server.join().unwrap();
    assert!(request.starts_with("GET /v1/models?limit=1000 "));
    assert!(request.contains("x-api-key: sk-ant-test"));
    assert!(request.contains(&format!("anthropic-version: {ANTHROPIC_VERSION}")));
    assert!(!request.to_lowercase().contains("authorization"));
    assert_eq!(models[0].id, "claude-opus-5-5");
    assert_eq!(models[0].label, "Claude Opus 5.5（claude-opus-5-5）");

    let (url, server) = serve_once(http(
        "401 Unauthorized",
        r#"{"error":{"message":"bad key sk-test-secret"}}"#,
    ));
    let error =
        tauri::async_runtime::block_on(fetch_models(Provider::Deepseek, &url, "sk-test-secret"))
            .unwrap_err();
    server.join().unwrap();
    assert!(error.contains("凭据无效"), "{error}");
    assert!(!error.contains("sk-test-secret"));

    assert!(parse_models(Provider::Deepseek, r#"{"data":[]}"#)
        .unwrap_err()
        .contains("没有可用"));
    assert!(parse_models(Provider::Deepseek, "<html>")
        .unwrap_err()
        .contains("格式无效"));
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
    let runtime = Arc::new(AiRuntime::default());
    let first = plan(Provider::Openai, &url);

    let task = {
        let runtime = runtime.clone();
        tauri::async_runtime::spawn(async move { run_test(&runtime, ready(first)).await })
    };
    // The slot is claimed before connecting, so once the server holds the request the run
    // is in flight and cannot finish on its own.
    accepted_rx
        .recv_timeout(WAIT)
        .expect("connection test never reached the holding server");
    assert!(runtime.is_running());
    let second = plan(Provider::Openai, &url);
    let busy = tauri::async_runtime::block_on(run_test(&runtime, ready(second))).unwrap_err();
    assert!(busy.contains("已有模型请求"));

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
    let anthropic = TestPlan {
        key: "sk-ant-test".into(),
        ..plan(Provider::Anthropic, url.trim_end_matches("/v1"))
    };
    let report =
        tauri::async_runtime::block_on(run_test(&AiRuntime::default(), ready(anthropic))).unwrap();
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
    let debug = format!("{:?}", plan(Provider::Anthropic, ANTHROPIC_ENDPOINT));
    assert!(!debug.contains("sk-test-secret"));
}

#[test]
fn disabled_settings_plan_nothing_and_corrupt_file_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    save_settings(dir.path(), AiSettings::default()).unwrap();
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
