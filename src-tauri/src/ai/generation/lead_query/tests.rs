use super::*;
use crate::ai::tests::{http, serve_once, MemoryStore};

const REQUEST: &str =
    "找德国做 vacuum flask 500ml 的进口商，不要 amazon 和 alibaba，员工 50 人以上";

fn plan(provider: Provider, endpoint: &str) -> TestPlan {
    let store = MemoryStore::default();
    set_credential(&store, provider, "sk-synthetic").unwrap();
    let mut plan = plan_request(
        AiSettings {
            enabled: true,
            provider,
            model: "synthetic-model".into(),
        },
        &store,
    )
    .unwrap();
    plan.endpoint = endpoint.into();
    plan
}

fn reply(output: &serde_json::Value) -> String {
    serde_json::json!({"model":"synthetic-model","choices":[{
        "finish_reason":"stop","message":{"content":output.to_string()}
    }],"usage":{"prompt_tokens":70,"completion_tokens":30}})
    .to_string()
}

fn good() -> serde_json::Value {
    serde_json::json!({
        "product":"vacuum flask 500ml","country":"DE","countryQuote":"德国",
        "buyerType":"importer","buyerTypeQuote":"进口商",
        "exclusions":["amazon","alibaba"],"unresolved":["员工 50 人以上"]
    })
}

fn with(field: &str, value: serde_json::Value) -> serde_json::Value {
    let mut output = good();
    output[field] = value;
    output
}

#[test]
fn sends_only_the_request_and_choices_and_returns_checked_conditions() {
    let (url, server) = serve_once(http("200 OK", &reply(&good())));
    let preview = tauri::async_runtime::block_on(run(&AiRuntime::default(), async {
        Ok((plan(Provider::Deepseek, &url), prepare(REQUEST)?))
    }))
    .unwrap();
    let raw = server.join().unwrap();
    let request: serde_json::Value =
        serde_json::from_str(raw.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    let payload: serde_json::Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    let mut sent: Vec<_> = payload.as_object().unwrap().keys().cloned().collect();
    sent.sort();
    assert_eq!(sent, ["countries", "request"]);
    assert_eq!(payload["request"], REQUEST);

    assert_eq!(preview.criteria.product, "vacuum flask 500ml");
    assert_eq!(preview.criteria.country, "DE");
    assert_eq!(preview.criteria.buyer_type, BuyerType::Importer);
    assert_eq!(preview.criteria.exclusions, ["amazon", "alibaba"]);
    assert!(preview
        .body
        .contains("目标国家：Germany（DE）（依据原话「德国」）"));
    assert!(preview.body.contains("未能放进条件的内容：员工 50 人以上"));
    // The platform, not the model, still writes the query.
    assert_eq!(
        crate::leads::build_query(preview.criteria).unwrap(),
        "\"vacuum flask 500ml\" importer Germany -\"amazon\" -\"alibaba\""
    );
}

#[test]
fn rejects_anything_the_request_does_not_say() {
    let p = plan(Provider::Openai, "http://localhost:1/v1");
    let context = prepare(REQUEST).unwrap();
    for output in [
        // Translated, invented or cut-off products and exclusions.
        with("product", "保温杯".into()),
        with("product", "vacuum flask 50".into()),
        with("product", "".into()),
        with("exclusions", serde_json::json!(["ebay"])),
        with("exclusions", serde_json::json!(["amazon，alibaba"])),
        with("unresolved", serde_json::json!(["ISO 认证"])),
        // Conditions without, or with invented, words behind them.
        with("countryQuote", "".into()),
        with("countryQuote", "法国".into()),
        with("country", "".into()),
        with("country", "XX".into()),
        with("buyerTypeQuote", "".into()),
        with("buyerType", "any".into()),
        with("buyerType", "reseller".into()),
        with("query", "\"vacuum flask\"".into()),
        with("unresolved", serde_json::json!(vec!["德国"; 9])),
        with("exclusions", serde_json::json!(vec!["amazon"; 11])),
    ] {
        assert!(parse(&p, &context, &reply(&output)).is_err(), "{output}");
    }
    assert!(parse(&p, &context, "not json").is_err());
}

#[test]
fn unstated_conditions_stay_open_and_requests_are_bounded() {
    let p = plan(Provider::Deepseek, "http://localhost:1/v1");
    let context = prepare("  德国和法国的 LED 灯买家  ").unwrap();
    let output = serde_json::json!({
        "product":"LED 灯","country":"","countryQuote":"","buyerType":"any",
        "buyerTypeQuote":"","exclusions":[],"unresolved":["德国和法国"]
    });
    let preview = parse(&p, &context, &reply(&output)).unwrap();
    assert_eq!(preview.criteria.country, "");
    assert_eq!(preview.criteria.buyer_type, BuyerType::Any);
    assert!(preview
        .body
        .contains("目标国家：不限国家（未从原话确定，填入时保留表单现有选择）"));
    assert!(preview.body.contains("未能放进条件的内容：德国和法国"));
    assert_eq!(preview.unresolved, ["德国和法国"]);
    // Pasted tabs, line breaks and special spaces still match word for word.
    let context = prepare("vacuum\u{a0}flask\t500ml\r\n进口商").unwrap();
    assert_eq!(context.request, "vacuum flask 500ml 进口商");
    let output = serde_json::json!({
        "product":"vacuum\u{3000}flask 500ml","country":"","countryQuote":"",
        "buyerType":"importer","buyerTypeQuote":"进口商","exclusions":[],"unresolved":[]
    });
    let preview = parse(&p, &context, &reply(&output)).unwrap();
    assert_eq!(preview.criteria.product, "vacuum flask 500ml");

    assert!(prepare(" \n ").is_err());
    assert!(prepare(&"长".repeat(501)).is_err());
    assert!(prepare("a\u{0}b").is_err());
    assert!(prepare("第一行\r\n第二行").is_ok());
}

#[test]
fn anthropic_requests_put_instructions_in_system() {
    let body = request(
        &plan(Provider::Anthropic, "http://localhost:1"),
        &prepare(REQUEST).unwrap(),
    );
    assert_eq!(body["system"], SYSTEM);
}
