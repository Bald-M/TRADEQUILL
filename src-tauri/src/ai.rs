//! Optional AI model service settings, credentials and connection test.
//!
//! Non-secret settings live in `ai-settings.json` under the app data directory;
//! API keys live only in the operating system credential store. The connection
//! test sends a fixed synthetic prompt and never includes business data.

use std::{
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use url::Url;

const SETTINGS_FILE: &str = "ai-settings.json";
const KEYRING_SERVICE: &str = "com.tradequill.desktop.ai";
const ANTHROPIC_ENDPOINT: &str = "https://api.anthropic.com";
const ANTHROPIC_VERSION: &str = "2026-10-21";
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5-5";
const TEST_PROMPT: &str = "This is a connection test. Reply with the single word OK.";
const TEST_MAX_OUTPUT_TOKENS: u32 = 64;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MODEL_LEN: usize = 200;
const MAX_KEY_LEN: usize = 512;
const MAX_URL_LEN: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    #[default]
    Anthropic,
    OpenaiCompatible,
}

impl Provider {
    fn account(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenaiCompatible => "openai-compatible",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettings {
    pub enabled: bool,
    pub provider: Provider,
    pub model: String,
    /// Only used by the OpenAI-compatible provider.
    pub base_url: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::Anthropic,
            model: DEFAULT_ANTHROPIC_MODEL.into(),
            base_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Processing {
    Local,
    Remote,
    Unconfigured,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub settings: AiSettings,
    pub credential_stored: bool,
    pub credential_error: Option<String>,
    pub settings_error: Option<String>,
    pub endpoint: Option<String>,
    pub processing: Processing,
    pub test_running: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionReport {
    pub provider: Provider,
    pub endpoint: String,
    pub processing: Processing,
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

/// Holds the cancel handle for the single in-flight connection test.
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
            return Err("已有连接测试在进行，请等待完成或先取消。".into());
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
        return Err("请填写模型名称。".into());
    }
    if model.chars().count() > MAX_MODEL_LEN || model.chars().any(char::is_control) {
        return Err("模型名称过长或包含无效字符。".into());
    }
    let base_url = match input.provider {
        Provider::Anthropic => String::new(),
        Provider::OpenaiCompatible if input.enabled => parse_endpoint(&input.base_url)?.0,
        Provider::OpenaiCompatible => input.base_url.trim().chars().take(MAX_URL_LEN).collect(),
    };
    Ok(AiSettings {
        enabled: input.enabled,
        provider: input.provider,
        model,
        base_url,
    })
}

fn is_loopback_host(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    }
}

/// Validates a user-configured OpenAI-compatible base URL.
/// Returns the normalized URL and whether it points at this machine.
fn parse_endpoint(raw: &str) -> Result<(String, bool), String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("请填写接口地址，例如 https://api.example.com/v1。".into());
    }
    if raw.len() > MAX_URL_LEN {
        return Err("接口地址过长。".into());
    }
    let url = Url::parse(raw).map_err(|_| "接口地址格式无效。".to_string())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("接口地址不能包含用户名或密码，请把密钥填在 API Key 中。".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("接口地址不能包含查询参数或片段。".into());
    }
    let local = is_loopback_host(&url);
    match url.scheme() {
        "https" => {}
        "http" if local => {}
        "http" => return Err("远端接口必须使用 https；http 仅允许本机地址。".into()),
        _ => return Err("接口地址只支持 http(s)。".into()),
    }
    Ok((url.as_str().trim_end_matches('/').to_string(), local))
}

fn endpoint_of(settings: &AiSettings) -> Result<(String, Processing), String> {
    match settings.provider {
        Provider::Anthropic => Ok((ANTHROPIC_ENDPOINT.into(), Processing::Remote)),
        Provider::OpenaiCompatible => {
            let (url, local) = parse_endpoint(&settings.base_url)?;
            Ok((
                url,
                if local {
                    Processing::Local
                } else {
                    Processing::Remote
                },
            ))
        }
    }
}

pub fn status(data_dir: &Path, store: &dyn SecretStore, test_running: bool) -> AiStatus {
    let (settings, settings_error) = match load_settings(data_dir) {
        Ok(settings) => (settings, None),
        Err(error) => (AiSettings::default(), Some(error)),
    };
    let (credential_stored, credential_error) = match store.get(settings.provider.account()) {
        Ok(secret) => (secret.is_some(), None),
        Err(error) => (false, Some(error)),
    };
    let (endpoint, processing) = match endpoint_of(&settings) {
        Ok((url, processing)) => (Some(url), processing),
        Err(_) => (None, Processing::Unconfigured),
    };
    AiStatus {
        settings,
        credential_stored,
        credential_error,
        settings_error,
        endpoint,
        processing,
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

pub fn clear_credential(store: &dyn SecretStore, provider: Provider) -> Result<(), String> {
    store.delete(provider.account())
}

/// Everything needed to send a test request, resolved before any network use.
pub struct TestPlan {
    provider: Provider,
    endpoint: String,
    processing: Processing,
    model: String,
    key: Option<String>,
}

pub fn plan_test(data_dir: &Path, store: &dyn SecretStore) -> Result<TestPlan, String> {
    let settings = load_settings(data_dir)?;
    if !settings.enabled {
        return Err("AI 服务未启用，未发送任何请求。".into());
    }
    let (endpoint, processing) = endpoint_of(&settings)?;
    let key = store.get(settings.provider.account())?;
    if key.is_none()
        && !(settings.provider == Provider::OpenaiCompatible && processing == Processing::Local)
    {
        return Err("尚未保存 API Key，未发送任何请求。".into());
    }
    Ok(TestPlan {
        provider: settings.provider,
        endpoint,
        processing,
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
            .field("key", &self.key.as_ref().map(|_| "[已隐藏]"))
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
        404 => "模型或接口地址不存在，请检查模型名称和接口地址",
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
        "无法连接到服务，请检查网络、接口地址或本地模型是否已启动。".into()
    } else if error.is_redirect() {
        "服务要求重定向，为避免凭据被转发已停止请求。".into()
    } else {
        "网络请求失败，请检查网络后重试。".into()
    }
}

fn request_body(plan: &TestPlan) -> serde_json::Value {
    match plan.provider {
        Provider::Anthropic => serde_json::json!({
            "model": plan.model,
            "max_tokens": TEST_MAX_OUTPUT_TOKENS,
            "messages": [{ "role": "user", "content": TEST_PROMPT }],
        }),
        Provider::OpenaiCompatible => serde_json::json!({
            "model": plan.model,
            "max_tokens": TEST_MAX_OUTPUT_TOKENS,
            "messages": [{ "role": "user", "content": TEST_PROMPT }],
        }),
    }
}

fn parse_success(plan: &TestPlan, body: &str, latency_ms: u64) -> Result<ConnectionReport, String> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "服务返回的内容不是有效的模型响应，请检查接口地址。")?;
    let (input, output) = match plan.provider {
        Provider::Anthropic => ("/usage/input_tokens", "/usage/output_tokens"),
        Provider::OpenaiCompatible => ("/usage/prompt_tokens", "/usage/completion_tokens"),
    };
    let looks_like_reply = match plan.provider {
        Provider::Anthropic => value.get("content").is_some_and(|c| c.is_array()),
        Provider::OpenaiCompatible => value.get("choices").is_some_and(|c| c.is_array()),
    };
    if !looks_like_reply {
        return Err("服务返回的内容不是有效的模型响应，请检查接口地址。".into());
    }
    Ok(ConnectionReport {
        provider: plan.provider,
        endpoint: plan.endpoint.clone(),
        processing: plan.processing,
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

async fn send(plan: &TestPlan) -> Result<ConnectionReport, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(|_| "无法初始化网络请求。")?;
    let request = match plan.provider {
        Provider::Anthropic => client
            .post(format!("{}/v1/messages", plan.endpoint))
            .header("x-api-key", plan.key.as_deref().unwrap_or_default())
            .header("anthropic-version", ANTHROPIC_VERSION),
        Provider::OpenaiCompatible => {
            let request = client.post(format!("{}/chat/completions", plan.endpoint));
            match plan.key.as_deref() {
                Some(key) => request.bearer_auth(key),
                None => request,
            }
        }
    };
    let started = Instant::now();
    let mut response = request
        .header("content-type", "application/json")
        .body(request_body(plan).to_string())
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
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err("服务响应超过大小上限，已停止读取。".into());
        }
        body.extend_from_slice(&chunk);
    }
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let body = String::from_utf8_lossy(&body);
    if status.is_redirection() {
        return Err("服务要求重定向，为避免凭据被转发已停止请求。".into());
    }
    if !status.is_success() {
        return Err(classify_status(status.as_u16(), &body, plan.key.as_deref()));
    }
    parse_success(plan, &body, latency_ms)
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
