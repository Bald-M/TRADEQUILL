//! Optional AI model service settings, credentials, model lists, connection test and
//! explicitly initiated model requests.
//!
//! Non-secret settings live in `ai-settings.json` under the app data directory;
//! API keys live only in the operating system credential store, one per vendor.
//! The connection test sends a fixed synthetic prompt and the model list request
//! sends only the key; neither includes business data.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

const SETTINGS_FILE: &str = "ai-settings.json";
const KEYRING_SERVICE: &str = "com.tradequill.desktop.ai";
const ANTHROPIC_ENDPOINT: &str = "https://api.anthropic.com";
const OPENAI_ENDPOINT: &str = "https://api.openai.com/v1";
const DEEPSEEK_ENDPOINT: &str = "https://api.deepseek.com";
const ANTHROPIC_VERSION: &str = "2026-10-21";
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5-5";
const TEST_PROMPT: &str = "This is a connection test. Reply with the single word OK.";
const TEST_MAX_OUTPUT_TOKENS: u32 = 64;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const MAX_MODEL_LIST_BYTES: usize = 512 * 1024;
const MAX_MODEL_OPTIONS: usize = 500;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MODEL_LEN: usize = 200;
const MAX_KEY_LEN: usize = 512;

/// Supported model vendors. Each has a fixed official endpoint and its own keychain entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    #[default]
    Anthropic,
    /// Settings saved before the vendor tabs used a custom OpenAI-compatible URL;
    /// they open as OpenAI and need that vendor's key saved again.
    #[serde(alias = "openai-compatible")]
    Openai,
    Deepseek,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Deepseek, Provider::Openai, Provider::Anthropic];

    fn account(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::Openai => "openai",
            Provider::Deepseek => "deepseek",
        }
    }

    pub fn endpoint(self) -> &'static str {
        match self {
            Provider::Anthropic => ANTHROPIC_ENDPOINT,
            Provider::Openai => OPENAI_ENDPOINT,
            Provider::Deepseek => DEEPSEEK_ENDPOINT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettings {
    pub enabled: bool,
    /// The vendor in use; only one is active at a time.
    pub provider: Provider,
    pub model: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::Anthropic,
            model: DEFAULT_ANTHROPIC_MODEL.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialStatus {
    pub provider: Provider,
    pub stored: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub settings: AiSettings,
    pub credentials: Vec<CredentialStatus>,
    pub settings_error: Option<String>,
    pub test_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionReport {
    pub provider: Provider,
    pub endpoint: String,
    pub requested_model: String,
    pub reported_model: Option<String>,
    pub latency_ms: u64,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

/// Credential storage boundary so tests never touch the real keychain.
pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

pub struct KeyringStore;

/// Keychain store under a caller-chosen service name (the agent-access
/// tokens use their own service, separate from the AI credentials).
pub struct NamedKeyring {
    pub service: &'static str,
}

impl NamedKeyring {
    fn entry(&self, account: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(self.service, account)
            .map_err(|_| "无法访问系统钥匙串，请检查系统凭据服务后重试。".to_string())
    }
}

impl SecretStore for NamedKeyring {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        match self.entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("读取系统钥匙串失败，请检查系统凭据服务后重试。".into()),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.entry(account)?
            .set_password(secret)
            .map_err(|_| "无法写入系统钥匙串，凭据未保存。".to_string())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match self.entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("无法从系统钥匙串删除凭据，请重试。".into()),
        }
    }
}

impl KeyringStore {
    const INNER: NamedKeyring = NamedKeyring {
        service: KEYRING_SERVICE,
    };
}

impl SecretStore for KeyringStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Self::INNER.get(account)
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        Self::INNER.set(account, secret)
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        Self::INNER.delete(account)
    }
}

pub mod chat;
pub mod generation;

/// Connection tests and answer generation share one cancellable request slot.
#[derive(Default)]
pub struct AiRuntime {
    /// Run id and cancel handle of the in-flight test.
    in_flight: Mutex<Option<(u64, oneshot::Sender<()>)>>,
    next_id: std::sync::atomic::AtomicU64,
}

impl AiRuntime {
    fn begin(&self) -> Result<(u64, oneshot::Receiver<()>), String> {
        let mut slot = self.in_flight.lock().map_err(|_| "AI 状态不可用。")?;
        if slot.is_some() {
            return Err("已有模型请求在进行，请等待完成或先取消。".into());
        }
        let id = self
            .next_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        *slot = Some((id, sender));
        Ok((id, receiver))
    }

    /// Clears the slot only if it still belongs to this run, so a newer run is untouched.
    fn finish(&self, id: u64) {
        if let Ok(mut slot) = self.in_flight.lock() {
            if slot.as_ref().is_some_and(|(current, _)| *current == id) {
                *slot = None;
            }
        }
    }

    /// Returns true when a running test was asked to stop.
    pub fn cancel(&self) -> bool {
        let taken = self.in_flight.lock().ok().and_then(|mut slot| slot.take());
        taken.is_some_and(|(_, sender)| sender.send(()).is_ok())
    }

    pub fn is_running(&self) -> bool {
        self.in_flight
            .lock()
            .map(|slot| slot.is_some())
            .unwrap_or(false)
    }
}

fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SETTINGS_FILE)
}

pub fn load_settings(data_dir: &Path) -> Result<AiSettings, String> {
    match fs::read(settings_path(data_dir)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "AI 设置文件已损坏，请重新保存设置。".to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AiSettings::default()),
        Err(_) => Err("无法读取 AI 设置文件。".into()),
    }
}

pub fn save_settings(data_dir: &Path, input: AiSettings) -> Result<AiSettings, String> {
    let settings = normalize(input)?;
    fs::create_dir_all(data_dir).map_err(|_| "无法创建应用数据目录。")?;
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|_| "无法写入 AI 设置。")?;
    let mut file = tempfile::NamedTempFile::new_in(data_dir).map_err(|_| "无法写入 AI 设置。")?;
    std::io::Write::write_all(&mut file, &bytes).map_err(|_| "无法写入 AI 设置。")?;
    file.persist(settings_path(data_dir))
        .map_err(|_| "无法保存 AI 设置。")?;
    Ok(settings)
}

fn normalize(input: AiSettings) -> Result<AiSettings, String> {
    let model = input.model.trim().to_string();
    if model.is_empty() {
        return Err("请选择模型。".into());
    }
    if model.chars().count() > MAX_MODEL_LEN || model.chars().any(char::is_control) {
        return Err("模型名称过长或包含无效字符。".into());
    }
    Ok(AiSettings {
        enabled: input.enabled,
        provider: input.provider,
        model,
    })
}

pub fn status(data_dir: &Path, store: &dyn SecretStore, test_running: bool) -> AiStatus {
    let (settings, settings_error) = match load_settings(data_dir) {
        Ok(settings) => (settings, None),
        Err(error) => (AiSettings::default(), Some(error)),
    };
    let credentials = Provider::ALL
        .into_iter()
        .map(|provider| match store.get(provider.account()) {
            Ok(secret) => CredentialStatus {
                provider,
                stored: secret.is_some(),
                error: None,
            },
            Err(error) => CredentialStatus {
                provider,
                stored: false,
                error: Some(error),
            },
        })
        .collect();
    AiStatus {
        settings,
        credentials,
        settings_error,
        test_running,
    }
}

pub fn set_credential(
    store: &dyn SecretStore,
    provider: Provider,
    key: &str,
) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("请填写 API Key。".into());
    }
    if key.len() > MAX_KEY_LEN || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("API Key 过长或包含空格等无效字符。".into());
    }
    store.set(provider.account(), key)
}

/// Keychain account used before the vendor tabs for a custom OpenAI-compatible URL.
const LEGACY_OPENAI_COMPATIBLE_ACCOUNT: &str = "openai-compatible";

pub fn clear_credential(store: &dyn SecretStore, provider: Provider) -> Result<(), String> {
    store.delete(provider.account())?;
    // Clearing the OpenAI key also removes the key the old custom-URL setting left behind.
    if provider == Provider::Openai {
        store.delete(LEGACY_OPENAI_COMPATIBLE_ACCOUNT)?;
    }
    Ok(())
}

/// Everything needed to send a test request, resolved before any network use.
pub struct TestPlan {
    provider: Provider,
    endpoint: String,
    model: String,
    key: String,
}

pub fn plan_test(data_dir: &Path, store: &dyn SecretStore) -> Result<TestPlan, String> {
    let settings = load_settings(data_dir)?;
    plan_request(settings, store)
}

fn plan_request(settings: AiSettings, store: &dyn SecretStore) -> Result<TestPlan, String> {
    if !settings.enabled {
        return Err("AI 服务未启用，未发送任何请求。".into());
    }
    let key = store
        .get(settings.provider.account())?
        .ok_or("尚未保存 API Key，未发送任何请求。")?;
    Ok(TestPlan {
        provider: settings.provider,
        endpoint: settings.provider.endpoint().into(),
        model: settings.model,
        key,
    })
}

impl std::fmt::Debug for TestPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestPlan")
            .field("provider", &self.provider)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("key", &"[已隐藏]")
            .finish()
    }
}

/// Hides the key in the full text before shortening, so no key fragment survives the cut.
fn redact(text: &str, key: Option<&str>) -> String {
    let text = match key.filter(|key| key.len() >= 4) {
        Some(key) => text.replace(key, "[已隐藏]"),
        None => text.to_string(),
    };
    text.chars().take(200).collect()
}

fn provider_message(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let message = value
        .pointer("/error/message")
        .or_else(|| value.pointer("/message"))
        .or_else(|| value.pointer("/error"))?;
    message.as_str().map(str::to_string)
}

/// Maps an unsuccessful HTTP status to a user-facing message without secrets.
pub fn classify_status(status: u16, body: &str, key: Option<&str>) -> String {
    let base = match status {
        400 => "请求被服务拒绝，请检查模型名称或账户额度",
        401 => "凭据无效或已过期，请更换 API Key",
        402 => "账户余额或额度不足",
        403 => "当前凭据没有访问该模型的权限",
        404 => "模型不存在或当前账户不可用，请重新选择模型",
        408 => "服务处理超时",
        413 => "请求内容超过服务限制",
        429 => "请求过于频繁或额度已用完，请稍后再试",
        529 => "服务暂时过载，请稍后再试",
        500..=599 => "服务暂时不可用，请稍后再试",
        _ => "服务返回了无法识别的错误",
    };
    match provider_message(body) {
        Some(detail) => format!("{base}（HTTP {status}：{}）。", redact(&detail, key)),
        None => format!("{base}（HTTP {status}）。"),
    }
}

fn classify_transport(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "连接超时，请检查网络或稍后再试。".into()
    } else if error.is_connect() {
        "无法连接到服务，请检查网络或代理设置。".into()
    } else if error.is_redirect() {
        "服务要求重定向，为避免凭据被转发已停止请求。".into()
    } else {
        "网络请求失败，请检查网络后重试。".into()
    }
}

fn request_body(plan: &TestPlan) -> serde_json::Value {
    let messages = serde_json::json!([{ "role": "user", "content": TEST_PROMPT }]);
    match plan.provider {
        // Newer OpenAI models reject `max_tokens` and take `max_completion_tokens`.
        Provider::Openai => serde_json::json!({
            "model": plan.model,
            "max_completion_tokens": TEST_MAX_OUTPUT_TOKENS,
            "messages": messages,
        }),
        Provider::Anthropic | Provider::Deepseek => serde_json::json!({
            "model": plan.model,
            "max_tokens": TEST_MAX_OUTPUT_TOKENS,
            "messages": messages,
        }),
    }
}

fn parse_success(plan: &TestPlan, body: &str, latency_ms: u64) -> Result<ConnectionReport, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "服务返回的内容不是有效的模型响应。")?;
    let (input, output, reply) = match plan.provider {
        Provider::Anthropic => ("/usage/input_tokens", "/usage/output_tokens", "content"),
        Provider::Openai | Provider::Deepseek => (
            "/usage/prompt_tokens",
            "/usage/completion_tokens",
            "choices",
        ),
    };
    if !value.get(reply).is_some_and(|c| c.is_array()) {
        return Err("服务返回的内容不是有效的模型响应。".into());
    }
    Ok(ConnectionReport {
        provider: plan.provider,
        endpoint: plan.endpoint.clone(),
        requested_model: plan.model.clone(),
        reported_model: value
            .get("model")
            .and_then(|m| m.as_str())
            .map(str::to_string),
        latency_ms,
        input_tokens: value.pointer(input).and_then(|v| v.as_u64()),
        output_tokens: value.pointer(output).and_then(|v| v.as_u64()),
    })
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(|_| "无法初始化网络请求。".to_string())
}

/// Adds the vendor's authentication headers.
fn authorize(
    request: reqwest::RequestBuilder,
    provider: Provider,
    key: &str,
) -> reqwest::RequestBuilder {
    match provider {
        Provider::Anthropic => request
            .header("x-api-key", key)
            .header("anthropic-version", ANTHROPIC_VERSION),
        Provider::Openai | Provider::Deepseek => request.bearer_auth(key),
    }
}

/// Sends a request and reads at most `limit` bytes of a successful response.
async fn fetch(
    request: reqwest::RequestBuilder,
    key: &str,
    limit: usize,
) -> Result<(String, u64), String> {
    let started = Instant::now();
    let mut response = request
        .send()
        .await
        .map_err(|error| classify_transport(&error))?;
    let status = response.status();
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| classify_transport(&error))?
    {
        if body.len() + chunk.len() > limit {
            return Err("服务响应超过大小上限，已停止读取。".into());
        }
        body.extend_from_slice(&chunk);
    }
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let body = String::from_utf8_lossy(&body).into_owned();
    if status.is_redirection() {
        return Err("服务要求重定向，为避免凭据被转发已停止请求。".into());
    }
    if !status.is_success() {
        return Err(classify_status(status.as_u16(), &body, Some(key)));
    }
    Ok((body, latency_ms))
}

/// Posts a JSON body to the vendor's chat endpoint with the planned key.
async fn send_body(
    plan: &TestPlan,
    body: serde_json::Value,
    timeout: Duration,
) -> Result<(String, u64), String> {
    let path = match plan.provider {
        Provider::Anthropic => "/v1/messages",
        Provider::Openai | Provider::Deepseek => "/chat/completions",
    };
    let request = authorize(
        client()?.post(format!("{}{path}", plan.endpoint)),
        plan.provider,
        &plan.key,
    )
    .header("content-type", "application/json")
    .timeout(timeout)
    .body(body.to_string());
    fetch(request, &plan.key, MAX_RESPONSE_BYTES).await
}

async fn send(plan: &TestPlan) -> Result<ConnectionReport, String> {
    let (body, latency_ms) = send_body(plan, request_body(plan), REQUEST_TIMEOUT).await?;
    parse_success(plan, &body, latency_ms)
}

/// OpenAI's list also holds embedding, audio, image and moderation models that cannot chat.
fn is_chat_model(provider: Provider, id: &str) -> bool {
    provider != Provider::Openai
        || ![
            "embedding",
            "whisper",
            "tts",
            "dall-e",
            "moderation",
            "transcribe",
            "image",
            "audio",
            "realtime",
            "davinci",
            "babbage",
            "instruct",
            "-pro",
            "computer-use",
            "sora",
            "codex",
        ]
        .iter()
        .any(|word| id.contains(word))
}

fn parse_models(provider: Provider, body: &str) -> Result<Vec<ModelOption>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "服务返回的模型列表格式无效。")?;
    let items = value
        .get("data")
        .and_then(|data| data.as_array())
        .ok_or("服务返回的模型列表格式无效。")?;
    let mut models: Vec<(i64, ModelOption)> = items
        .iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.trim();
            if id.is_empty()
                || id.chars().count() > MAX_MODEL_LEN
                || id.chars().any(char::is_control)
                || !is_chat_model(provider, id)
            {
                return None;
            }
            let label = item
                .get("display_name")
                .and_then(|name| name.as_str())
                .map(str::trim)
                .filter(|name| !name.is_empty() && *name != id)
                .map_or_else(|| id.to_string(), |name| format!("{name}（{id}）"));
            let created = item.get("created").and_then(|c| c.as_i64()).unwrap_or(0);
            Some((
                created,
                ModelOption {
                    id: id.to_string(),
                    label,
                },
            ))
        })
        .collect();
    // Anthropic already lists newest first; OpenAI-style lists carry `created`.
    if provider != Provider::Anthropic {
        models.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    }
    let mut seen = std::collections::HashSet::new();
    models.retain(|(_, model)| seen.insert(model.id.clone()));
    models.truncate(MAX_MODEL_OPTIONS);
    if models.is_empty() {
        return Err("该账户没有可用的对话模型。".into());
    }
    Ok(models.into_iter().map(|(_, model)| model).collect())
}

/// Reads the vendor's model list with its saved key; sends no business data.
pub async fn fetch_models(
    provider: Provider,
    endpoint: &str,
    key: &str,
) -> Result<Vec<ModelOption>, String> {
    let url = match provider {
        Provider::Anthropic => format!("{endpoint}/v1/models?limit=1000"),
        Provider::Openai | Provider::Deepseek => format!("{endpoint}/models"),
    };
    let request = authorize(client()?.get(url).timeout(REQUEST_TIMEOUT), provider, key);
    let (body, _) = fetch(request, key, MAX_MODEL_LIST_BYTES).await?;
    parse_models(provider, &body)
}

pub fn model_list_key(store: &dyn SecretStore, provider: Provider) -> Result<String, String> {
    store
        .get(provider.account())?
        .ok_or_else(|| "请先保存该厂商的 API Key，再获取模型列表。".to_string())
}

/// Sends one bounded synthetic request. No automatic retry: the user retries explicitly.
/// The test slot is claimed before the plan is resolved, so disabling AI while the plan
/// is being read cancels this run instead of racing past it.
pub async fn run_test(
    runtime: &AiRuntime,
    plan: impl std::future::Future<Output = Result<TestPlan, String>>,
) -> Result<ConnectionReport, String> {
    let (id, cancelled) = runtime.begin()?;
    let result = tokio::select! {
        result = async { send(&plan.await?).await } => result,
        Ok(()) = cancelled => Err("已取消连接测试。已发出的请求内容无法撤回，但应用不会再处理其响应。".into()),
    };
    runtime.finish(id);
    result
}

#[cfg(test)]
mod tests;
