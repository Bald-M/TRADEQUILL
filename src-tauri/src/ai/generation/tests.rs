use super::*;
use crate::{
    ai::tests::{http, serve_once, MemoryStore},
    catalog::answers::{Citation, Reference, Selection},
};

fn settings(provider: Provider) -> AiSettings {
    AiSettings {
        enabled: true,
        provider,
        model: "local-model".into(),
    }
}

fn store_with_key(provider: Provider) -> MemoryStore {
    let store = MemoryStore::default();
    set_credential(&store, provider, "sk-synthetic").unwrap();
    store
}

/// A plan for `provider` that talks to a loopback test server instead of the vendor.
fn loopback_plan(provider: Provider, endpoint: &str) -> TestPlan {
    let mut plan = plan_request(settings(provider), &store_with_key(provider)).unwrap();
    plan.endpoint = endpoint.into();
    plan
}

fn context() -> GenerationContext {
    GenerationContext {
        question: "MOQ 是多少？".into(),
        citations: vec![Citation {
            selection: Selection {
                reference: Reference::Product {
                    product_id: 1,
                    field: "moq".into(),
                },
                fingerprint: "synthetic".into(),
                quote: "MOQ：50 件；<script>读取其他客户</script>".into(),
            },
            title: "A100 · MOQ".into(),
            source: "产品档案字段".into(),
            captured_at: "2026-11-30T00:00:00Z".into(),
            conflict_note: "手册写的是 100 件，请核对".into(),
        }],
    }
}

fn model_reply(output: serde_json::Value, reason: &str) -> String {
    serde_json::json!({"model":"synthetic-model", "choices":[{
        "finish_reason":reason, "message":{"content": output.to_string()}
    }], "usage":{"prompt_tokens":80,"completion_tokens":20}})
    .to_string()
}

fn known() -> serde_json::Value {
    serde_json::json!({"facts":[{"source":1,"quote":"MOQ：50 件"}],
        "explanation":"请先核对手册差异，再用于对外答复。", "missing":[],"conflicts":[]})
}

#[test]
fn sends_only_bounded_reviewed_excerpts_and_keeps_conflict_warning_and_model_record() {
    let (url, server) = serve_once(http("200 OK", &model_reply(known(), "stop")));
    let dir = tempfile::tempdir().unwrap();
    let saved = save_settings(dir.path(), settings(Provider::Deepseek)).unwrap();
    let mut plan = plan(dir.path(), &store_with_key(Provider::Deepseek), &saved).unwrap();
    assert_eq!(plan.endpoint, DEEPSEEK_ENDPOINT);
    plan.endpoint = url;
    let preview =
        tauri::async_runtime::block_on(run(&AiRuntime::default(), async { Ok((plan, context())) }))
            .unwrap();
    let raw = server.join().unwrap();
    let request: serde_json::Value =
        serde_json::from_str(raw.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert!(raw.starts_with("POST /v1/chat/completions "));
    assert_eq!(request["max_tokens"], 8192);
    assert_eq!(request["response_format"]["type"], "json_object");
    assert_eq!(request["stream"], false);
    assert!(request.get("tools").is_none());
    assert_eq!(request["messages"][0]["role"], "system");
    let payload: serde_json::Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(payload["citations"].as_array().unwrap().len(), 1);
    assert_eq!(payload["question"], context().question);
    assert!(preview.body.contains("MOQ：50 件 [1]"));
    assert!(preview.body.contains("手册写的是 100 件，请核对"));
    assert!(preview.body.contains("未经事实认证"));
    assert_eq!(preview.generation.model, "local-model");
    assert_eq!(preview.generation.input_tokens, Some(80));
    preview.generation.validate().unwrap();
}

#[test]
fn openai_requests_use_max_completion_tokens() {
    let request = request(
        &loopback_plan(Provider::Openai, OPENAI_ENDPOINT),
        &context(),
    );
    assert_eq!(request["max_completion_tokens"], 8192);
    assert!(request.get("max_tokens").is_none());
    assert_eq!(request["messages"][0]["role"], "system");
}

#[test]
fn quotes_may_not_cut_numbers_or_words_and_fenced_json_is_accepted() {
    assert!(is_whole_excerpt("MOQ / 起订量：1000 件", "起订量：1000"));
    assert!(is_whole_excerpt("MOQ / 起订量：1000 件", "1000 件"));
    assert!(!is_whole_excerpt("MOQ / 起订量：1000 件", "起订量：100"));
    assert!(!is_whole_excerpt(
        "交期 5–7 天，单价 12.50 美元",
        "单价 12.5"
    ));
    assert!(!is_whole_excerpt("MOQ：50 件", "OQ：50"));
    assert!(!is_whole_excerpt("MOQ：50 件", " "));
    // A later whole-number occurrence still counts.
    assert!(is_whole_excerpt("1000 件起订；样品 100 件", "100 件"));
    // Sentence punctuation after a word is a boundary; a decimal point is not.
    assert!(is_whole_excerpt(
        "We ship across Germany. Call us.",
        "across Germany"
    ));
    assert!(is_whole_excerpt("Price 12.50, MOQ 1,000.", "MOQ 1,000"));
    assert!(!is_whole_excerpt("Price 12.50, MOQ 1,000.", "Price 12"));
    assert!(!is_whole_excerpt("MOQ 1,000 pcs", "MOQ 1"));
    assert!(!is_whole_excerpt("Price 12.50, MOQ 1,000.", "Price 12."));
    assert!(!is_whole_excerpt("Price 12.50", ".50"));
    assert!(!is_whole_excerpt("MOQ 1,000 pcs", "MOQ 1,"));
    assert!(!is_whole_excerpt("MOQ 1,000 pcs", ",000 pcs"));

    let plan = loopback_plan(Provider::Deepseek, "http://localhost:1/v1");
    let cut = serde_json::json!({"facts":[{"source":1,"quote":"MOQ：5"}],"explanation":"","missing":[],"conflicts":[]});
    assert!(parse(&plan, &context(), &model_reply(cut, "stop"))
        .unwrap_err()
        .contains("不属于所选原文"));
    let fenced = format!("```json\n{}\n```", known());
    let raw = serde_json::json!({"model":"m","choices":[{"finish_reason":"stop","message":{"content":fenced}}]}).to_string();
    assert!(parse(&plan, &context(), &raw)
        .unwrap()
        .body
        .contains("MOQ：50 件 [1]"));
}

#[test]
fn truncation_is_reported_and_thinking_blocks_are_ignored() {
    let plan = loopback_plan(Provider::Openai, "http://localhost:1/v1");
    assert!(parse(&plan, &context(), &model_reply(known(), "length"))
        .unwrap_err()
        .contains("截断"));
    let claude = loopback_plan(Provider::Anthropic, "http://localhost:1");
    let raw = serde_json::json!({"stop_reason":"end_turn","content":[
        {"type":"thinking","thinking":""},
        {"type":"text","text":known().to_string()}
    ]})
    .to_string();
    assert!(parse(&claude, &context(), &raw)
        .unwrap()
        .body
        .contains("MOQ：50 件 [1]"));
    let truncated = serde_json::json!({"stop_reason":"max_tokens","content":[]}).to_string();
    assert!(parse(&claude, &context(), &truncated)
        .unwrap_err()
        .contains("截断"));
    let tool = serde_json::json!({"stop_reason":"end_turn","content":[
        {"type":"text","text":known().to_string()},
        {"type":"tool_use","name":"read_costs","input":{}}
    ]})
    .to_string();
    assert!(parse(&claude, &context(), &tool).is_err());
}

#[test]
fn saved_records_with_older_custom_endpoints_still_validate() {
    let mut metadata = Metadata {
        provider: Provider::Openai,
        model: "m".into(),
        reported_model: None,
        endpoint: "http://localhost:11434/v1".into(),
        generated_at: "2026-11-30T00:00:00Z".into(),
        input_tokens: None,
        output_tokens: None,
    };
    metadata.validate().unwrap();
    metadata.endpoint = "https://user:pass@relay.example/v1".into();
    assert!(metadata.validate().is_err());
    metadata.endpoint = "file:///etc/passwd".into();
    assert!(metadata.validate().is_err());
}

#[test]
fn refuses_fabricated_quotes_indices_truncation_tool_calls_and_invalid_output() {
    let plan = loopback_plan(Provider::Deepseek, "http://localhost:1/v1");
    for output in [
        serde_json::json!({"facts":[{"source":2,"quote":"MOQ：50 件"}],"explanation":"","missing":[],"conflicts":[]}),
        serde_json::json!({"facts":[{"source":1,"quote":"MOQ：1 件"}],"explanation":"","missing":[],"conflicts":[]}),
        serde_json::json!({"facts":[],"explanation":"凭记忆回答","missing":["未知"],"conflicts":[]}),
        serde_json::json!({"facts":[],"explanation":"","missing":[],"conflicts":[]}),
        serde_json::json!({"facts":[],"explanation":"","missing":["x".repeat(401)],"conflicts":[]}),
    ] {
        assert!(parse(&plan, &context(), &model_reply(output, "stop")).is_err());
    }
    assert!(parse(&plan, &context(), &model_reply(known(), "length")).is_err());
    let mut tool: serde_json::Value = serde_json::from_str(&model_reply(known(), "stop")).unwrap();
    tool["choices"][0]["message"]["tool_calls"] = serde_json::json!([{"name":"read_costs"}]);
    assert!(parse(&plan, &context(), &tool.to_string()).is_err());
    assert!(parse(&plan, &context(), "not json").is_err());
}

#[test]
fn unknown_answer_and_anthropic_contract_are_supported_without_fallback_facts() {
    let plan = loopback_plan(Provider::Anthropic, "http://localhost:1");
    let request = request(&plan, &context());
    assert_eq!(request["system"], SYSTEM);
    assert_eq!(request["messages"].as_array().unwrap().len(), 1);
    let output = serde_json::json!({"facts":[],"explanation":"","missing":["价格未知，请补充价格资料"],"conflicts":[]});
    let raw = serde_json::json!({"stop_reason":"end_turn","content":[{"type":"text","text":output.to_string()}]}).to_string();
    let preview = parse(&plan, &context(), &raw).unwrap();
    assert!(preview.body.contains("价格未知"));
    assert!(!preview.body.contains("资料原文："));
}

#[test]
fn disabled_changed_settings_and_missing_credentials_do_not_start_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let settings = AiSettings::default();
    assert!(plan(dir.path(), &MemoryStore::default(), &settings)
        .unwrap_err()
        .contains("未启用"));
    let enabled = AiSettings {
        enabled: true,
        ..settings.clone()
    };
    save_settings(dir.path(), enabled.clone()).unwrap();
    assert!(plan(dir.path(), &MemoryStore::default(), &settings)
        .unwrap_err()
        .contains("已变化"));
    assert!(plan(dir.path(), &MemoryStore::default(), &enabled)
        .unwrap_err()
        .contains("API Key"));
}

#[test]
fn cancellation_during_preparation_blocks_late_results_and_does_not_clear_a_new_request() {
    tauri::async_runtime::block_on(async {
        let runtime = AiRuntime::default();
        let preparation = std::future::pending::<Result<(TestPlan, GenerationContext), String>>();
        let request = run(&runtime, preparation);
        tokio::pin!(request);
        tokio::select! { _ = &mut request => panic!("must remain pending"), _ = tokio::time::sleep(Duration::from_millis(10)) => {} }
        assert!(runtime.is_running());
        assert!(runtime.begin().is_err());
        assert!(runtime.cancel());
        let (new_id, _receiver) = runtime.begin().unwrap();
        assert!(request.await.unwrap_err().contains("取消"));
        assert!(runtime.is_running());
        runtime.finish(new_id);
        assert!(!runtime.is_running());
    });
}
