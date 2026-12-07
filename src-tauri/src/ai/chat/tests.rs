use super::*;
use crate::ai::tests::{serve_once, MemoryStore};

fn database() -> Connection {
    let mut connection = Connection::open_in_memory().unwrap();
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .unwrap();
    let transaction = connection.transaction().unwrap();
    migrate(&transaction).unwrap();
    transaction.commit().unwrap();
    connection
}

fn choice(provider: Provider, model: &str) -> ModelChoice {
    ModelChoice {
        provider,
        model: model.into(),
    }
}

fn plan(provider: Provider, endpoint: &str) -> TestPlan {
    TestPlan {
        provider,
        endpoint: endpoint.into(),
        model: "test-model".into(),
        key: "sk-chat-secret".into(),
    }
}

fn reply(text: &str, status: Status) -> Outcome {
    Outcome {
        reply: Some(Reply {
            provider: Provider::Deepseek,
            model: "deepseek-chat".into(),
            text: text.into(),
            status,
            reported_model: Some("deepseek-chat".into()),
            input_tokens: Some(12),
            output_tokens: None,
        }),
        error: None,
    }
}

fn sse(events: &[&str]) -> String {
    let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn feed_all(plan: &TestPlan, body: &str) -> (Outcome, String) {
    let mut state = Stream::new(plan);
    let mut seen = String::new();
    let mut buffer = body.as_bytes().to_vec();
    buffer.push(b'\n');
    state.feed(&mut buffer, &mut |text: &str| seen.push_str(text));
    (state.end(None), seen)
}

#[test]
fn sessions_are_created_renamed_switched_and_deleted_with_their_messages() {
    let mut db = database();
    let session = create_session(&db, choice(Provider::Deepseek, " deepseek-chat ")).unwrap();
    assert_eq!(session.title, DEFAULT_TITLE);
    assert_eq!(session.model, "deepseek-chat");

    let first = add_user_message(
        &mut db,
        session.id,
        "\n  Rewrite this email politely please, it is for an overseas buyer\nsecond line",
        &choice(Provider::Deepseek, "deepseek-chat"),
    )
    .unwrap();
    assert_eq!(first.role, "user");
    let named = list_sessions(&db).unwrap().remove(0);
    assert_eq!(named.title, "Rewrite this email politely pl…");

    let renamed = rename_session(&db, session.id, "  邮件改写 ").unwrap();
    assert_eq!(renamed.title, "邮件改写");
    assert!(rename_session(&db, session.id, "  ").is_err());
    assert!(rename_session(&db, session.id, "a\nb").is_err());
    assert!(rename_session(&db, 999, "x").is_err());

    let switched = set_session_model(
        &db,
        session.id,
        choice(Provider::Anthropic, "claude-opus-5-5"),
    )
    .unwrap();
    assert_eq!(switched.provider, Provider::Anthropic);
    // A second message keeps the custom title.
    add_user_message(
        &mut db,
        session.id,
        "again",
        &choice(Provider::Anthropic, "claude-opus-5-5"),
    )
    .unwrap();
    assert_eq!(list_sessions(&db).unwrap()[0].title, "邮件改写");

    delete_session(&db, session.id).unwrap();
    assert!(list_sessions(&db).unwrap().is_empty());
    let left: i64 = db
        .query_row("SELECT count(*) FROM chat_messages", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0);
    assert!(messages(&db, session.id).is_err());
}

#[test]
fn rejects_empty_or_oversized_messages_and_invalid_models() {
    let mut db = database();
    let session = create_session(&db, choice(Provider::Openai, "gpt-5")).unwrap();
    let pick = choice(Provider::Openai, "gpt-5");
    assert!(add_user_message(&mut db, session.id, "  \n", &pick).is_err());
    let long = "字".repeat(MAX_MESSAGE + 1);
    assert!(add_user_message(&mut db, session.id, &long, &pick).is_err());
    assert!(add_user_message(&mut db, 999, "hi", &pick).is_err());
    assert!(create_session(&db, choice(Provider::Openai, "  ")).is_err());
    assert!(set_session_model(&db, session.id, choice(Provider::Openai, "bad\nmodel")).is_err());
}

#[test]
fn history_merges_same_role_turns_and_regenerate_replaces_the_last_reply() {
    let mut db = database();
    let pick = choice(Provider::Deepseek, "deepseek-chat");
    let session = create_session(&db, pick.clone()).unwrap();
    assert!(history(&db, session.id, false).is_err());

    add_user_message(&mut db, session.id, "one", &pick).unwrap();
    // A failed send leaves the user message without a reply; the next one merges with it.
    add_user_message(&mut db, session.id, "two", &pick).unwrap();
    let (turns, replace) = history(&db, session.id, false).unwrap();
    assert_eq!(replace, None);
    assert_eq!(
        turns,
        vec![Turn {
            role: "user",
            content: "one\n\ntwo".into()
        }]
    );

    let saved = save_outcome(
        &mut db,
        session.id,
        None,
        reply("first answer", Status::Complete),
    )
    .unwrap()
    .message
    .unwrap();
    assert_eq!(saved.status, Status::Complete);
    assert_eq!(saved.input_tokens, Some(12));
    assert_eq!(saved.output_tokens, None);
    assert!(history(&db, session.id, false).is_err());

    let (turns, replace) = history(&db, session.id, true).unwrap();
    assert_eq!(replace, Some(saved.id));
    assert_eq!(turns.len(), 1);

    // A regenerate that produced no text keeps the old reply.
    let failed = save_outcome(
        &mut db,
        session.id,
        replace,
        Outcome {
            reply: None,
            error: Some("凭据无效".into()),
        },
    )
    .unwrap();
    assert!(failed.message.is_none());
    assert_eq!(failed.error.as_deref(), Some("凭据无效"));
    assert_eq!(messages(&db, session.id).unwrap().len(), 3);

    let partial = save_outcome(
        &mut db,
        session.id,
        replace,
        reply("second", Status::Interrupted),
    )
    .unwrap()
    .message
    .unwrap();
    let all = messages(&db, session.id).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[2].id, partial.id);
    assert_eq!(all[2].content, "second");
    assert_eq!(all[2].status, Status::Interrupted);
    assert_eq!(all[2].provider, Some(Provider::Deepseek));

    // A reply to a deleted session is refused.
    delete_session(&db, session.id).unwrap();
    assert!(save_outcome(&mut db, session.id, None, reply("late", Status::Complete)).is_err());
}

#[test]
fn parses_openai_compatible_streams_with_usage() {
    let plan = plan(Provider::Deepseek, "https://api.deepseek.com");
    let body = [
        r#"data: {"model":"deepseek-chat","choices":[{"delta":{"role":"assistant","content":""}}]}"#,
        r#"data: {"model":"deepseek-chat","choices":[{"delta":{"reasoning_content":"thinking"}}]}"#,
        r#"data: {"model":"deepseek-chat","choices":[{"delta":{"content":"你好"}}]}"#,
        "",
        r#"data: {"model":"deepseek-chat","choices":[{"delta":{"content":"，世界"},"finish_reason":"stop"}]}"#,
        r#"data: {"model":"deepseek-chat","choices":[],"usage":{"prompt_tokens":9,"completion_tokens":4}}"#,
        "data: [DONE]",
    ]
    .join("\r\n");
    let (outcome, seen) = feed_all(&plan, &body);
    assert_eq!(seen, "你好，世界");
    assert!(outcome.error.is_none());
    let reply = outcome.reply.unwrap();
    assert_eq!(reply.text, "你好，世界");
    assert_eq!(reply.status, Status::Complete);
    assert_eq!(reply.reported_model.as_deref(), Some("deepseek-chat"));
    assert_eq!(
        (reply.input_tokens, reply.output_tokens),
        (Some(9), Some(4))
    );

    let (outcome, _) = feed_all(
        &plan,
        r#"data: {"choices":[{"delta":{"content":"cut"},"finish_reason":"length"}]}
data: [DONE]"#,
    );
    let reply = outcome.reply.unwrap();
    assert_eq!(reply.status, Status::Truncated);
    assert_eq!(reply.input_tokens, None);
}

#[test]
fn parses_anthropic_streams_and_skips_thinking() {
    let plan = plan(Provider::Anthropic, "https://api.anthropic.com");
    let body = r#"event: message_start
data: {"type":"message_start","message":{"model":"claude-opus-5-5","usage":{"input_tokens":21,"output_tokens":1}}}

event: ping
data: {"type":"ping"}

data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hello"}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":" there"}}
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}
data: {"type":"message_stop"}"#;
    let (outcome, seen) = feed_all(&plan, body);
    assert_eq!(seen, "Hello there");
    let reply = outcome.reply.unwrap();
    assert_eq!(reply.status, Status::Complete);
    assert_eq!(reply.reported_model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(
        (reply.input_tokens, reply.output_tokens),
        (Some(21), Some(7))
    );

    let (outcome, _) = feed_all(
        &plan,
        r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"part"}}
data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
    );
    assert_eq!(outcome.reply.as_ref().unwrap().status, Status::Interrupted);
    assert!(outcome.error.unwrap().contains("Overloaded"));
}

#[test]
fn a_stream_that_stops_early_keeps_text_as_interrupted() {
    let plan = plan(Provider::Openai, "https://api.openai.com/v1");
    let (outcome, _) = feed_all(&plan, r#"data: {"choices":[{"delta":{"content":"half"}}]}"#);
    assert_eq!(outcome.reply.unwrap().status, Status::Interrupted);
    assert!(outcome.error.unwrap().contains("连接中断"));

    let (outcome, _) = feed_all(&plan, "");
    assert!(outcome.reply.is_none());
    assert!(outcome.error.is_some());
}

#[test]
fn a_utf8_character_split_across_chunks_is_kept_whole() {
    let plan = plan(Provider::Deepseek, "https://api.deepseek.com");
    let line =
        "data: {\"choices\":[{\"delta\":{\"content\":\"好\"},\"finish_reason\":\"stop\"}]}\n";
    let bytes = line.as_bytes();
    let split = line.find('好').unwrap() + 1;
    let mut state = Stream::new(&plan);
    let mut buffer = bytes[..split].to_vec();
    let mut seen = String::new();
    state.feed(&mut buffer, &mut |t: &str| seen.push_str(t));
    assert!(seen.is_empty());
    buffer.extend_from_slice(&bytes[split..]);
    state.feed(&mut buffer, &mut |t: &str| seen.push_str(t));
    assert_eq!(seen, "好");
}

#[test]
fn plan_requires_enabled_ai_and_the_chosen_vendors_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::default();
    let pick = choice(Provider::Openai, "gpt-5");
    let err = super::plan(dir.path(), &store, pick.clone()).unwrap_err();
    assert!(err.contains("未启用"), "{err}");

    save_settings(
        dir.path(),
        AiSettings {
            enabled: true,
            provider: Provider::Anthropic,
            model: DEFAULT_ANTHROPIC_MODEL.into(),
        },
    )
    .unwrap();
    let err = super::plan(dir.path(), &store, pick.clone()).unwrap_err();
    assert!(err.contains("API Key"), "{err}");

    // The chat may use any vendor with a saved key, not only the settings' active one.
    store.set("openai", "sk-openai").unwrap();
    let planned = super::plan(dir.path(), &store, pick).unwrap();
    assert_eq!(planned.provider, Provider::Openai);
    assert_eq!(planned.model, "gpt-5");
    assert_eq!(planned.endpoint, OPENAI_ENDPOINT);
}

#[test]
fn sends_only_session_turns_and_streams_the_reply() {
    let (url, server) = serve_once(sse(&[
        r#"{"model":"gpt-5","choices":[{"delta":{"content":"Hi"}}]}"#,
        r#"{"model":"gpt-5","choices":[{"delta":{"content":"!"},"finish_reason":"stop"}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":2}}"#,
        "[DONE]",
    ]));
    let runtime = AiRuntime::default();
    let turns = vec![
        Turn {
            role: "user",
            content: "hello".into(),
        },
        Turn {
            role: "assistant",
            content: "earlier".into(),
        },
        Turn {
            role: "user",
            content: "again".into(),
        },
    ];
    let mut seen = Vec::new();
    let (outcome, ()) = tauri::async_runtime::block_on(run(
        &runtime,
        std::future::ready(Ok((plan(Provider::Openai, &url), turns, ()))),
        |text| seen.push(text.to_string()),
    ))
    .unwrap();
    assert_eq!(seen, ["Hi", "!"]);
    let reply = outcome.reply.unwrap();
    assert_eq!(reply.status, Status::Complete);
    assert_eq!(reply.output_tokens, Some(2));
    assert!(!runtime.is_running());

    let request = server.join().unwrap();
    assert!(request.starts_with("POST /v1/chat/completions"));
    let body: serde_json::Value =
        serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..]).unwrap();
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"]["include_usage"], true);
    assert_eq!(
        body["messages"],
        serde_json::json!([
            {"role":"user","content":"hello"},
            {"role":"assistant","content":"earlier"},
            {"role":"user","content":"again"}
        ])
    );
    // Only the turns go out: no system prompt, tools or other data.
    assert_eq!(body.as_object().unwrap().len(), 4);
}

#[test]
fn http_errors_are_classified_without_the_key() {
    let (url, server) = serve_once(crate::ai::tests::http(
        "401 Unauthorized",
        r#"{"error":{"message":"Invalid key sk-chat-secret"}}"#,
    ));
    let runtime = AiRuntime::default();
    let (outcome, ()) = tauri::async_runtime::block_on(run(
        &runtime,
        std::future::ready(Ok((
            plan(Provider::Anthropic, &url),
            vec![Turn {
                role: "user",
                content: "hi".into(),
            }],
            (),
        ))),
        |_| {},
    ))
    .unwrap();
    server.join().unwrap();
    assert!(outcome.reply.is_none());
    let error = outcome.error.unwrap();
    assert!(error.contains("凭据无效"), "{error}");
    assert!(!error.contains("sk-chat-secret"));
}

#[test]
fn stopping_before_the_reply_keeps_nothing_and_frees_the_slot() {
    let runtime = AiRuntime::default();
    let result = tauri::async_runtime::block_on(async {
        let pending = run(
            &runtime,
            std::future::pending::<Result<(TestPlan, Vec<Turn>, ()), String>>(),
            |_| {},
        );
        tokio::pin!(pending);
        tokio::select! {
            biased;
            result = &mut pending => result,
            _ = std::future::ready(()) => {
                assert!(runtime.cancel());
                pending.await
            }
        }
    });
    assert_eq!(result.unwrap_err(), STOPPED);
    assert!(!runtime.is_running());
}

#[test]
fn schema_fourteen_upgrades_to_fifteen_and_restarts_keep_chats() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    crate::storage::initialize(root.clone()).unwrap();
    let path = root.join("tradequill.sqlite3");
    let db = Connection::open(&path).unwrap();
    crate::storage::undo_schema_15(&db);
    db.execute_batch(
        "INSERT INTO customers(name, company, email, phone, country, source, notes)
         VALUES ('Kept', '', '', '', '', '', '');
         PRAGMA user_version = 14;",
    )
    .unwrap();
    drop(db);

    // A failing upgrade rolls back as a whole and leaves schema 14 in place.
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE chat_messages(blocker TEXT);")
        .unwrap();
    assert!(crate::storage::initialize(root.clone()).is_err());
    let version: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 14);
    db.execute_batch("DROP TABLE chat_messages;").unwrap();

    crate::storage::initialize(root.clone()).unwrap();
    let mut db = crate::storage::open(root.clone()).unwrap();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 15);
    let kept: String = db
        .query_row("SELECT name FROM customers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, "Kept");

    let pick = choice(Provider::Deepseek, "deepseek-chat");
    let session = create_session(&db, pick.clone()).unwrap();
    add_user_message(&mut db, session.id, "hello", &pick).unwrap();
    drop(db);
    crate::storage::initialize(root.clone()).unwrap();
    let db = crate::storage::open(root).unwrap();
    assert_eq!(list_sessions(&db).unwrap().len(), 1);
    assert_eq!(messages(&db, session.id).unwrap()[0].content, "hello");
}
