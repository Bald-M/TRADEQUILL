//! General-purpose AI chat: local sessions and messages, streamed replies.
//!
//! A request carries only what the user typed in this session and the session's earlier
//! messages; no customer, quote or knowledge data is attached. Sessions and messages live
//! in the local SQLite database and are never synced. Keys are read from the credential
//! store per request and never written to the database.

use super::*;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

pub const DEFAULT_TITLE: &str = "新对话";
const MAX_TITLE: usize = 80;
const AUTO_TITLE: usize = 30;
const MAX_MESSAGE: usize = 20_000;
/// The history sent with each message is cut to the newest turns within this many
/// characters, so long sessions do not grow every request without bound.
const MAX_HISTORY: usize = 60_000;
/// A reply longer than this stops reading and is kept as truncated.
const MAX_REPLY_BYTES: usize = 512 * 1024;
/// Anthropic requires an explicit output limit; the other vendors use their defaults.
const ANTHROPIC_MAX_TOKENS: u32 = 8192;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);
/// Reasoning models can stay silent for a while before the first visible text.
const IDLE_TIMEOUT: Duration = Duration::from_secs(180);

pub fn migrate(transaction: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    transaction.execute_batch(
        "CREATE TABLE chat_sessions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            provider TEXT NOT NULL CHECK (provider IN ('deepseek', 'openai', 'anthropic')),
            model TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
         );
         CREATE TABLE chat_messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id INTEGER NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
            role TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
            content TEXT NOT NULL,
            status TEXT NOT NULL CHECK (status IN ('complete', 'interrupted', 'truncated')),
            provider TEXT CHECK (provider IN ('deepseek', 'openai', 'anthropic')),
            model TEXT,
            reported_model TEXT,
            input_tokens INTEGER,
            output_tokens INTEGER,
            created_at TEXT NOT NULL
         );
         CREATE INDEX chat_messages_by_session ON chat_messages(session_id, id);",
    )
}

/// The vendor and model a message is sent with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoice {
    pub provider: Provider,
    pub model: String,
}

impl ModelChoice {
    fn normalized(self) -> Result<Self, String> {
        let settings = normalize(AiSettings {
            enabled: true,
            provider: self.provider,
            model: self.model,
        })?;
        Ok(Self {
            provider: settings.provider,
            model: settings.model,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: i64,
    pub title: String,
    pub provider: Provider,
    pub model: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Complete,
    /// Stopped by the user or cut off by a network error; the text received is kept.
    Interrupted,
    /// The vendor's or the app's output limit was reached.
    Truncated,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Complete => "complete",
            Status::Interrupted => "interrupted",
            Status::Truncated => "truncated",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "interrupted" => Status::Interrupted,
            "truncated" => Status::Truncated,
            _ => Status::Complete,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i64,
    pub session_id: i64,
    pub role: String,
    pub content: String,
    pub status: Status,
    pub provider: Option<Provider>,
    pub model: Option<String>,
    pub reported_model: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub created_at: String,
}

/// What the command reports once the user message is stored: the saved reply, if any
/// text arrived, and the error that ended the request, if one did.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub message: Option<Message>,
    pub error: Option<String>,
}

fn provider_text(provider: Provider) -> &'static str {
    provider.account()
}

fn provider_from(text: &str) -> rusqlite::Result<Provider> {
    Provider::ALL
        .into_iter()
        .find(|provider| provider.account() == text)
        .ok_or_else(|| {
            rusqlite::Error::InvalidColumnType(0, text.into(), rusqlite::types::Type::Text)
        })
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn db_error(error: rusqlite::Error) -> String {
    format!("读写本地对话记录失败：{error}")
}

fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
    Ok(Session {
        id: row.get(0)?,
        title: row.get(1)?,
        provider: provider_from(&row.get::<_, String>(2)?)?,
        model: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

const SESSION_COLUMNS: &str = "id, title, provider, model, created_at, updated_at";
const MESSAGE_COLUMNS: &str = "id, session_id, role, content, status, provider, model, \
     reported_model, input_tokens, output_tokens, created_at";

fn message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: row.get(0)?,
        session_id: row.get(1)?,
        role: row.get(2)?,
        content: row.get(3)?,
        status: Status::parse(&row.get::<_, String>(4)?),
        provider: row
            .get::<_, Option<String>>(5)?
            .map(|text| provider_from(&text))
            .transpose()?,
        model: row.get(6)?,
        reported_model: row.get(7)?,
        input_tokens: row.get(8)?,
        output_tokens: row.get(9)?,
        created_at: row.get(10)?,
    })
}

fn session(connection: &Connection, id: i64) -> Result<Session, String> {
    connection
        .query_row(
            &format!("SELECT {SESSION_COLUMNS} FROM chat_sessions WHERE id = ?1"),
            [id],
            session_row,
        )
        .optional()
        .map_err(db_error)?
        .ok_or_else(|| "该会话不存在或已删除，请刷新会话列表。".to_string())
}

pub fn list_sessions(connection: &Connection) -> Result<Vec<Session>, String> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT {SESSION_COLUMNS} FROM chat_sessions ORDER BY updated_at DESC, id DESC"
        ))
        .map_err(db_error)?;
    let rows = statement.query_map([], session_row).map_err(db_error)?;
    rows.collect::<Result<_, _>>().map_err(db_error)
}

pub fn create_session(connection: &Connection, choice: ModelChoice) -> Result<Session, String> {
    let choice = choice.normalized()?;
    let at = now();
    connection
        .execute(
            "INSERT INTO chat_sessions(title, provider, model, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![
                DEFAULT_TITLE,
                provider_text(choice.provider),
                choice.model,
                at
            ],
        )
        .map_err(db_error)?;
    session(connection, connection.last_insert_rowid())
}

pub fn rename_session(connection: &Connection, id: i64, title: &str) -> Result<Session, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("会话名称不能为空。".into());
    }
    if title.chars().count() > MAX_TITLE || title.chars().any(char::is_control) {
        return Err(format!(
            "会话名称不能超过 {MAX_TITLE} 个字符，且不能包含换行等控制字符。"
        ));
    }
    let changed = connection
        .execute(
            "UPDATE chat_sessions SET title = ?2 WHERE id = ?1",
            params![id, title],
        )
        .map_err(db_error)?;
    if changed == 0 {
        return Err("该会话不存在或已删除，请刷新会话列表。".into());
    }
    session(connection, id)
}

/// Deleting a session removes its messages with it.
pub fn delete_session(connection: &Connection, id: i64) -> Result<(), String> {
    connection
        .execute("DELETE FROM chat_sessions WHERE id = ?1", [id])
        .map_err(db_error)?;
    Ok(())
}

/// Changes the model used for later messages; earlier messages keep their own record.
pub fn set_session_model(
    connection: &Connection,
    id: i64,
    choice: ModelChoice,
) -> Result<Session, String> {
    let choice = choice.normalized()?;
    let changed = connection
        .execute(
            "UPDATE chat_sessions SET provider = ?2, model = ?3 WHERE id = ?1",
            params![id, provider_text(choice.provider), choice.model],
        )
        .map_err(db_error)?;
    if changed == 0 {
        return Err("该会话不存在或已删除，请刷新会话列表。".into());
    }
    session(connection, id)
}

pub fn messages(connection: &Connection, session_id: i64) -> Result<Vec<Message>, String> {
    session(connection, session_id)?;
    let mut statement = connection
        .prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM chat_messages WHERE session_id = ?1 ORDER BY id"
        ))
        .map_err(db_error)?;
    let rows = statement
        .query_map([session_id], message_row)
        .map_err(db_error)?;
    rows.collect::<Result<_, _>>().map_err(db_error)
}

fn auto_title(content: &str) -> String {
    let line = content.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.unwrap_or(DEFAULT_TITLE);
    let mut title: String = line
        .chars()
        .filter(|c| !c.is_control())
        .take(AUTO_TITLE)
        .collect();
    if line.chars().count() > AUTO_TITLE {
        title.push('…');
    }
    title
}

/// Stores the user's message and makes `choice` the session's model for what follows.
/// A session still carrying the default name is named after its first message.
pub fn add_user_message(
    connection: &mut Connection,
    session_id: i64,
    content: &str,
    choice: &ModelChoice,
) -> Result<Message, String> {
    if content.trim().is_empty() {
        return Err("请输入消息内容。".into());
    }
    if content.chars().count() > MAX_MESSAGE {
        return Err(format!("单条消息不能超过 {MAX_MESSAGE} 个字符。"));
    }
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let current = session(&transaction, session_id)?;
    let first: bool = transaction
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM chat_messages WHERE session_id = ?1)",
            [session_id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    let title = if first && current.title == DEFAULT_TITLE {
        auto_title(content)
    } else {
        current.title
    };
    let at = now();
    transaction
        .execute(
            "INSERT INTO chat_messages(session_id, role, content, status, created_at)
             VALUES (?1, 'user', ?2, 'complete', ?3)",
            params![session_id, content, at],
        )
        .map_err(db_error)?;
    let id = transaction.last_insert_rowid();
    transaction
        .execute(
            "UPDATE chat_sessions SET title = ?2, provider = ?3, model = ?4, updated_at = ?5
             WHERE id = ?1",
            params![
                session_id,
                title,
                provider_text(choice.provider),
                choice.model,
                at
            ],
        )
        .map_err(db_error)?;
    transaction.commit().map_err(db_error)?;
    message(connection, id)
}

fn message(connection: &Connection, id: i64) -> Result<Message, String> {
    connection
        .query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM chat_messages WHERE id = ?1"),
            [id],
            message_row,
        )
        .map_err(db_error)
}

/// One turn of the request. Consecutive turns of the same role are merged, since a
/// send that failed leaves a user message without a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub role: &'static str,
    pub content: String,
}

/// The history to send. When regenerating, a trailing assistant reply is left out and
/// its id returned so the new reply can replace it.
pub fn history(
    connection: &Connection,
    session_id: i64,
    regenerate: bool,
) -> Result<(Vec<Turn>, Target), String> {
    let created_at = session(connection, session_id)?.created_at;
    let mut all = messages(connection, session_id)?;
    let mut replace = None;
    if regenerate && all.last().is_some_and(|m| m.role == "assistant") {
        replace = all.pop().map(|m| m.id);
    }
    if !all.last().is_some_and(|m| m.role == "user") {
        return Err("没有等待回复的消息。".into());
    }
    let mut turns: Vec<Turn> = Vec::new();
    for message in all.into_iter().filter(|m| !m.content.trim().is_empty()) {
        let role = if message.role == "user" {
            "user"
        } else {
            "assistant"
        };
        match turns.last_mut() {
            Some(last) if last.role == role => {
                last.content.push_str("\n\n");
                last.content.push_str(&message.content);
            }
            _ => turns.push(Turn {
                role,
                content: message.content,
            }),
        }
    }
    // Keep the newest turns within the budget; the request must start with a user turn.
    let mut total: usize = turns.iter().map(|t| t.content.chars().count()).sum();
    while turns.len() > 1 && (total > MAX_HISTORY || turns[0].role != "user") {
        total -= turns.remove(0).content.chars().count();
    }
    Ok((
        turns,
        Target {
            session_id,
            created_at,
            replace,
        },
    ))
}

/// Where a reply goes: the session as it was when the request started (so a database
/// replaced meanwhile cannot receive it) and the reply it replaces, if regenerating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub session_id: i64,
    pub created_at: String,
    pub replace: Option<i64>,
}

/// A reply as received, before it is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub provider: Provider,
    pub model: String,
    pub text: String,
    pub status: Status,
    pub reported_model: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

/// Stores the outcome of a request: a reply with text replaces `replace` (the previous
/// last reply when regenerating). Without text nothing changes, so a failed regenerate
/// keeps the old reply.
pub fn save_outcome(
    connection: &mut Connection,
    target: Target,
    outcome: Outcome,
) -> Result<SendResult, String> {
    let Target {
        session_id,
        created_at,
        replace,
    } = target;
    let Some(reply) = outcome.reply.filter(|reply| !reply.text.is_empty()) else {
        return Ok(SendResult {
            message: None,
            error: outcome.error,
        });
    };
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    if session(&transaction, session_id)?.created_at != created_at {
        return Err("本地数据已被替换，这条回复未保存。".into());
    }
    if let Some(id) = replace {
        transaction
            .execute(
                "DELETE FROM chat_messages WHERE id = ?1 AND session_id = ?2 AND role = 'assistant'",
                params![id, session_id],
            )
            .map_err(db_error)?;
    }
    let at = now();
    let tokens = |value: Option<u64>| value.and_then(|v| i64::try_from(v).ok());
    transaction
        .execute(
            "INSERT INTO chat_messages(session_id, role, content, status, provider, model,
                reported_model, input_tokens, output_tokens, created_at)
             VALUES (?1, 'assistant', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                session_id,
                reply.text,
                reply.status.as_str(),
                provider_text(reply.provider),
                reply.model,
                reply.reported_model,
                tokens(reply.input_tokens),
                tokens(reply.output_tokens),
                at
            ],
        )
        .map_err(db_error)?;
    let id = transaction.last_insert_rowid();
    transaction
        .execute(
            "UPDATE chat_sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, at],
        )
        .map_err(db_error)?;
    transaction.commit().map_err(db_error)?;
    Ok(SendResult {
        message: Some(message(connection, id)?),
        error: outcome.error,
    })
}

/// Resolves the vendor, model and key before any network use. AI must be enabled and
/// the chosen vendor's key saved; nothing is sent otherwise.
pub fn plan(
    data_dir: &Path,
    store: &dyn SecretStore,
    choice: ModelChoice,
) -> Result<TestPlan, String> {
    let settings = load_settings(data_dir)?;
    let choice = choice.normalized()?;
    plan_request(
        AiSettings {
            enabled: settings.enabled,
            provider: choice.provider,
            model: choice.model,
        },
        store,
    )
}

fn request_body(plan: &TestPlan, turns: &[Turn]) -> serde_json::Value {
    let messages: Vec<_> = turns
        .iter()
        .map(|turn| serde_json::json!({ "role": turn.role, "content": turn.content }))
        .collect();
    match plan.provider {
        Provider::Anthropic => serde_json::json!({
            "model": plan.model,
            "max_tokens": ANTHROPIC_MAX_TOKENS,
            "stream": true,
            "messages": messages,
        }),
        Provider::Openai | Provider::Deepseek => serde_json::json!({
            "model": plan.model,
            "stream": true,
            "stream_options": { "include_usage": true },
            "messages": messages,
        }),
    }
}

/// How a request ended: the text received so far, if any, and the error that ended it.
#[derive(Debug)]
pub struct Outcome {
    pub reply: Option<Reply>,
    pub error: Option<String>,
}

/// Accumulates one streamed reply from server-sent event lines.
struct Stream {
    key: String,
    reply: Reply,
    finished: bool,
    error: Option<String>,
}

impl Stream {
    fn new(plan: &TestPlan) -> Self {
        Self {
            key: plan.key.clone(),
            reply: Reply {
                provider: plan.provider,
                model: plan.model.clone(),
                text: String::new(),
                status: Status::Interrupted,
                reported_model: None,
                input_tokens: None,
                output_tokens: None,
            },
            finished: false,
            error: None,
        }
    }

    /// Applies one `data:` payload and returns the new visible text, if any.
    fn apply(&mut self, data: &str) -> Option<String> {
        if data == "[DONE]" {
            self.finished = true;
            return None;
        }
        let value: serde_json::Value = serde_json::from_str(data).ok()?;
        if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
            let detail = error
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("未知错误");
            self.error = Some(format!(
                "服务在生成中途返回错误：{}",
                super::redact(detail, Some(&self.key))
            ));
            self.finished = true;
            return None;
        }
        let text = match self.reply.provider {
            Provider::Anthropic => self.apply_anthropic(&value),
            Provider::Openai | Provider::Deepseek => self.apply_openai(&value),
        };
        text.filter(|text| !text.is_empty())
    }

    fn apply_anthropic(&mut self, value: &serde_json::Value) -> Option<String> {
        match value["type"].as_str()? {
            "message_start" => {
                let message = &value["message"];
                self.set_model(message["model"].as_str());
                self.reply.input_tokens = message["usage"]["input_tokens"].as_u64();
                None
            }
            // Thinking blocks are not part of the answer.
            "content_block_delta" if value["delta"]["type"] == "text_delta" => {
                value["delta"]["text"].as_str().map(str::to_string)
            }
            "message_delta" => {
                if let Some(output) = value["usage"]["output_tokens"].as_u64() {
                    self.reply.output_tokens = Some(output);
                }
                if let Some(input) = value["usage"]["input_tokens"].as_u64() {
                    self.reply.input_tokens = Some(input);
                }
                self.reply.status = match value["delta"]["stop_reason"].as_str() {
                    Some("max_tokens") => Status::Truncated,
                    _ => Status::Complete,
                };
                None
            }
            "message_stop" => {
                self.finished = true;
                None
            }
            _ => None,
        }
    }

    fn apply_openai(&mut self, value: &serde_json::Value) -> Option<String> {
        self.set_model(value["model"].as_str());
        let usage = &value["usage"];
        if usage.is_object() {
            self.reply.input_tokens = usage["prompt_tokens"].as_u64();
            self.reply.output_tokens = usage["completion_tokens"].as_u64();
        }
        let choice = &value["choices"][0];
        match choice["finish_reason"].as_str() {
            Some("length") => self.reply.status = Status::Truncated,
            Some(_) => self.reply.status = Status::Complete,
            None => {}
        }
        // DeepSeek's reasoning text (`reasoning_content`) is not part of the answer.
        choice["delta"]["content"].as_str().map(str::to_string)
    }

    fn set_model(&mut self, model: Option<&str>) {
        if let Some(model) = model.filter(|m| {
            !m.is_empty() && m.chars().count() <= MAX_MODEL_LEN && !m.chars().any(char::is_control)
        }) {
            self.reply.reported_model = Some(model.to_string());
        }
    }

    /// Feeds complete lines from `buffer`, leaving any partial line in place.
    fn feed(&mut self, buffer: &mut Vec<u8>, on_text: &mut impl FnMut(&str)) {
        while let Some(end) = buffer.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            if let Some(text) = self.apply(data.trim()) {
                if self.reply.text.len() + text.len() > MAX_REPLY_BYTES {
                    self.reply.status = Status::Truncated;
                    self.error = Some("回复超过应用的长度上限，已停止接收。".into());
                    self.finished = true;
                    return;
                }
                self.reply.text.push_str(&text);
                on_text(&text);
            }
            if self.finished {
                return;
            }
        }
    }

    fn end(mut self, error: Option<String>) -> Outcome {
        let error = error.or(self.error.take());
        if !self.finished && error.is_none() {
            return self.end(Some("连接中断，回复不完整。".into()));
        }
        if error.is_none() && self.reply.text.is_empty() {
            return Outcome {
                reply: None,
                error: Some(
                    "模型没有返回可显示的内容（可能输出额度用在了推理上，或被服务过滤），可重新生成或换用其他模型。"
                        .into(),
                ),
            };
        }
        if error.is_some() && self.reply.status == Status::Complete {
            self.reply.status = Status::Interrupted;
        }
        // The stream ended normally without naming a stop reason.
        if error.is_none() && self.reply.status == Status::Interrupted {
            self.reply.status = Status::Complete;
        }
        Outcome {
            reply: (!self.reply.text.is_empty()).then_some(self.reply),
            error,
        }
    }
}

const STOPPED: &str = "已停止生成（手动停止，或 AI 设置、API Key、本地数据已更改）。";

/// Sends the request and streams the reply, keeping whatever text arrived when the user
/// stops, the connection drops or a limit is reached.
async fn stream(
    plan: &TestPlan,
    turns: &[Turn],
    cancelled: &mut oneshot::Receiver<()>,
    on_text: &mut impl FnMut(&str),
) -> Outcome {
    let mut state = Stream::new(plan);
    let path = match plan.provider {
        Provider::Anthropic => "/v1/messages",
        Provider::Openai | Provider::Deepseek => "/chat/completions",
    };
    let client = match client() {
        Ok(client) => client,
        Err(error) => return state.end(Some(error)),
    };
    let request = authorize(
        client.post(format!("{}{path}", plan.endpoint)),
        plan.provider,
        &plan.key,
    )
    .header("content-type", "application/json")
    .header("accept", "text/event-stream")
    .body(request_body(plan, turns).to_string());

    let sent = tokio::select! {
        biased;
        _ = &mut *cancelled => return state.end(Some(STOPPED.into())),
        sent = tokio::time::timeout(RESPONSE_TIMEOUT, request.send()) => sent,
    };
    let mut response = match sent {
        Err(_) => return state.end(Some("等待服务响应超时，请稍后重试。".into())),
        Ok(Err(error)) => return state.end(Some(classify_transport(&error))),
        Ok(Ok(response)) => response,
    };
    let status = response.status();
    if status.is_redirection() {
        return state.end(Some("服务要求重定向，为避免凭据被转发已停止请求。".into()));
    }
    if !status.is_success() {
        let mut body = Vec::new();
        while let Ok(Ok(Some(chunk))) = tokio::time::timeout(IDLE_TIMEOUT, response.chunk()).await {
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                break;
            }
            body.extend_from_slice(&chunk);
        }
        let body = String::from_utf8_lossy(&body);
        return state.end(Some(classify_status(
            status.as_u16(),
            &body,
            Some(&plan.key),
        )));
    }

    let mut buffer = Vec::new();
    loop {
        let chunk = tokio::select! {
            biased;
            _ = &mut *cancelled => return state.end(Some(STOPPED.into())),
            chunk = tokio::time::timeout(IDLE_TIMEOUT, response.chunk()) => chunk,
        };
        match chunk {
            Err(_) => return state.end(Some("等待服务响应超时，已收到的内容已保留。".into())),
            Ok(Err(error)) => return state.end(Some(classify_transport(&error))),
            Ok(Ok(None)) => {
                buffer.push(b'\n');
                state.feed(&mut buffer, on_text);
                return state.end(None);
            }
            Ok(Ok(Some(chunk))) => {
                buffer.extend_from_slice(&chunk);
                state.feed(&mut buffer, on_text);
                if state.finished {
                    return state.end(None);
                }
            }
        }
    }
}

/// Runs one chat request through the chat slot. `prepare` stores the user's message and
/// reads the history; its errors mean nothing was stored or sent. It is short and runs to
/// completion even if stopped meanwhile, so a stored message is never reported as unsent;
/// the stop then takes effect before anything is sent. `on_text` receives each piece of
/// visible text as it arrives.
pub async fn run<C>(
    runtime: &AiRuntime,
    prepare: impl std::future::Future<Output = Result<(TestPlan, Vec<Turn>, C), String>>,
    mut on_text: impl FnMut(&str),
) -> Result<(Outcome, C), String> {
    let (id, mut cancelled) = runtime.begin()?;
    let result = async {
        let (plan, turns, context) = prepare.await?;
        Ok((
            stream(&plan, &turns, &mut cancelled, &mut on_text).await,
            context,
        ))
    }
    .await;
    runtime.finish(id);
    result
}

#[cfg(test)]
mod tests;
