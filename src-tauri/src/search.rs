//! Optional public search: the connection test and user-started lead and competitor
//! searches share one runtime.
//! Never reads business data or fetches result URLs.

use std::{fs, path::Path, sync::Mutex, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::ai::SecretStore;

pub const ENDPOINT: &str = "https://api.search.brave.com/res/v1/web/search";
pub const TEST_QUERY: &str = "Brave Search API documentation";
const SETTINGS_FILE: &str = "search-settings.json";
const ACCOUNT: &str = "search-brave";
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_RESULTS: usize = 3;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSettings {
    pub enabled: bool,
    /// Reading public pages is a separate choice; it needs no search key.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_pages: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchStatus {
    pub settings: SearchSettings,
    pub settings_error: Option<String>,
    pub credential_stored: bool,
    pub credential_error: Option<String>,
    pub test_running: bool,
    pub endpoint: &'static str,
    pub test_query: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub description: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchReport {
    pub results: Vec<SearchResult>,
    pub omitted_results: usize,
    pub retrieved_at: String,
}

/// One web search. Built only by platform code; IPC never passes a raw URL or endpoint.
pub struct WebQuery {
    pub q: String,
    pub count: usize,
    /// Two-letter Brave country code, e.g. "DE".
    pub country: Option<String>,
    /// Ask only for web results so 20 results stay within the response cap.
    pub web_only: bool,
}

impl WebQuery {
    fn connection_test() -> Self {
        Self {
            q: TEST_QUERY.into(),
            count: MAX_RESULTS,
            country: None,
            web_only: false,
        }
    }
}

#[derive(Default)]
struct State {
    next_id: u64,
    active: Option<(u64, oneshot::Sender<()>)>,
}

/// Serializes configuration writes and test preparation, independently of model tests.
#[derive(Default)]
pub struct SearchRuntime(Mutex<State>);

pub struct PreparedTest {
    id: u64,
    cancelled: oneshot::Receiver<()>,
    key: String,
}

impl SearchRuntime {
    pub fn is_running(&self) -> bool {
        self.0.lock().map(|s| s.active.is_some()).unwrap_or(false)
    }

    pub fn cancel(&self) -> Result<bool, String> {
        let mut state = self.0.lock().map_err(|_| "搜索测试状态不可用。")?;
        Ok(state
            .active
            .take()
            .is_some_and(|(_, tx)| tx.send(()).is_ok()))
    }

    /// A successful configuration/credential change cancels the old request before new tests start.
    pub fn update<T>(&self, write: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let mut state = self.0.lock().map_err(|_| "搜索测试状态不可用。")?;
        let saved = write()?;
        if let Some((_, tx)) = state.active.take() {
            let _ = tx.send(());
        }
        Ok(saved)
    }

    /// Called on the blocking pool: file/keychain reads never hold up the UI thread.
    pub fn prepare(&self, dir: &Path, store: &dyn SecretStore) -> Result<PreparedTest, String> {
        let mut state = self.0.lock().map_err(|_| "搜索测试状态不可用。")?;
        if state.active.is_some() {
            return Err(
                "已有搜索在进行（连接测试、线索智搜或竞品搜索），请等待完成或先取消。".into(),
            );
        }
        if !load_settings(dir)?.enabled {
            return Err("公开搜索未启用，未发送任何请求。".into());
        }
        let key = store
            .get(ACCOUNT)?
            .ok_or("尚未保存搜索 API Key，未发送任何请求。")?;
        validate_key(&key)?;
        let id = state.next_id;
        state.next_id = state.next_id.wrapping_add(1);
        let (tx, cancelled) = oneshot::channel();
        state.active = Some((id, tx));
        Ok(PreparedTest { id, cancelled, key })
    }

    fn finish(&self, id: u64) {
        if let Ok(mut state) = self.0.lock() {
            if state
                .active
                .as_ref()
                .is_some_and(|(current, _)| *current == id)
            {
                state.active = None;
            }
        }
    }
}

pub(crate) fn load_settings(dir: &Path) -> Result<SearchSettings, String> {
    match fs::read(dir.join(SETTINGS_FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "搜索设置文件已损坏，请重新保存设置。".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SearchSettings::default()),
        Err(_) => Err("无法读取搜索设置文件。".into()),
    }
}

pub fn save_settings(dir: &Path, settings: SearchSettings) -> Result<SearchSettings, String> {
    fs::create_dir_all(dir).map_err(|_| "无法创建应用数据目录。")?;
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|_| "无法写入搜索设置。")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法写入搜索设置。")?;
    std::io::Write::write_all(&mut file, &bytes).map_err(|_| "无法写入搜索设置。")?;
    file.persist(dir.join(SETTINGS_FILE))
        .map_err(|_| "无法保存搜索设置。")?;
    Ok(settings)
}

pub fn status(dir: &Path, store: &dyn SecretStore, test_running: bool) -> SearchStatus {
    let (settings, settings_error) = match load_settings(dir) {
        Ok(value) => (value, None),
        Err(error) => (SearchSettings::default(), Some(error)),
    };
    let (credential_stored, credential_error) = match store.get(ACCOUNT) {
        Ok(value) => (value.is_some(), None),
        Err(error) => (false, Some(error)),
    };
    SearchStatus {
        settings,
        settings_error,
        credential_stored,
        credential_error,
        test_running,
        endpoint: ENDPOINT,
        test_query: TEST_QUERY,
    }
}

fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty()
        || key.len() > 512
        || !key.is_ascii()
        || key.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("搜索 API Key 为空、过长或包含无效字符。".into());
    }
    Ok(())
}

pub fn set_credential(store: &dyn SecretStore, key: &str) -> Result<(), String> {
    let key = key.trim();
    validate_key(key)?;
    store.set(ACCOUNT, key)
}

pub fn clear_credential(store: &dyn SecretStore) -> Result<(), String> {
    store.delete(ACCOUNT)
}

fn status_error(code: u16) -> String {
    let message = match code {
        401 => "搜索凭据无效或已过期，请更换 API Key",
        402 => "搜索账户余额或额度不足",
        403 => "搜索账户没有访问权限，请检查订阅和 API Key",
        408 => "搜索服务处理超时",
        429 => "搜索限流或额度已用完，请稍后重试",
        500..=599 => "搜索服务暂时不可用，请稍后重试",
        _ => "搜索请求被拒绝，请检查账户和服务配置",
    };
    // Do not surface provider bodies: they can echo credentials or arbitrary source text.
    format!("{message}（HTTP {code}）。")
}

fn transport_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "搜索请求超时，请检查网络后重试。".into()
    } else {
        "无法连接搜索服务，请检查网络后重试。".into()
    }
}

#[cfg(test)]
fn parse_success(body: &[u8], key: &str) -> Result<SearchReport, String> {
    parse_results(body, key, MAX_RESULTS)
}

fn parse_results(body: &[u8], key: &str, limit: usize) -> Result<SearchReport, String> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "搜索服务返回了无效响应。")?;
    if value.get("type").and_then(|v| v.as_str()) != Some("search") {
        return Err("搜索服务返回了无法识别的响应。".into());
    }
    let rows = match value.pointer("/web/results") {
        Some(serde_json::Value::Array(rows)) => rows.as_slice(),
        None if value.get("web").is_none() => &[],
        _ => return Err("搜索服务返回了无效的网页结果。".into()),
    };
    let mut results = Vec::new();
    let mut omitted_results = rows.len().saturating_sub(limit);
    for row in rows.iter().take(limit) {
        let title = row.get("title").and_then(|v| v.as_str());
        let url = row.get("url").and_then(|v| v.as_str());
        // Only show public HTTPS links as inert text. Never fetch URLs or interpret HTML.
        let safe_url = url.and_then(|v| url::Url::parse(v).ok()).filter(|url| {
            url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
                && url.port_or_known_default() == Some(443)
                && matches!(url.host(), Some(url::Host::Domain(host)) if host.contains('.') && host != "localhost" && !host.ends_with(".localhost") && !host.ends_with(".local") && !host.ends_with(".internal"))
        });
        let Some((title, url)) = title.filter(|v| !v.trim().is_empty()).zip(safe_url) else {
            omitted_results += 1;
            continue;
        };
        // Treat even success fields as untrusted; echoed credentials must not reach the UI.
        let clean = |text: &str, limit| text.replace(key, "[已隐藏]").chars().take(limit).collect();
        results.push(SearchResult {
            title: clean(title, 300),
            url: clean(url.as_str(), 2048),
            description: clean(
                row.get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or(""),
                1000,
            ),
        });
    }
    Ok(SearchReport {
        results,
        omitted_results,
        retrieved_at: chrono::Utc::now().to_rfc3339(),
    })
}

async fn send(endpoint: &str, key: &str, query: &WebQuery) -> Result<SearchReport, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "无法初始化搜索请求。")?;
    let mut url = url::Url::parse(endpoint).map_err(|_| "搜索接口地址无效。")?;
    {
        let count = query.count.to_string();
        let mut pairs = url.query_pairs_mut();
        pairs.extend_pairs([("q", query.q.as_str()), ("count", count.as_str())]);
        if let Some(country) = &query.country {
            pairs.append_pair("country", country);
        }
        if query.web_only {
            pairs.append_pair("result_filter", "web");
        }
        pairs.extend_pairs([("text_decorations", "false"), ("spellcheck", "false")]);
    }
    let mut response = client
        .get(url)
        .header("X-Subscription-Token", key)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(transport_error)?;
    let status = response.status();
    if status.is_redirection() {
        return Err("搜索服务要求重定向，为避免凭据跨站已停止请求。".into());
    }
    if !status.is_success() {
        return Err(status_error(status.as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
    {
        return Err("搜索响应超过 256 KiB 上限，已停止读取。".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err("搜索响应超过 256 KiB 上限，已停止读取。".into());
        }
        body.extend_from_slice(&chunk);
    }
    parse_results(&body, key, query.count)
}

pub async fn run_test(
    runtime: &SearchRuntime,
    prepared: PreparedTest,
) -> Result<SearchReport, String> {
    run_at(runtime, prepared, ENDPOINT, &WebQuery::connection_test()).await
}

/// A user-started search with platform-built parameters, bounded like the connection test.
pub async fn run_query(
    runtime: &SearchRuntime,
    prepared: PreparedTest,
    query: WebQuery,
) -> Result<SearchReport, String> {
    run_at(runtime, prepared, ENDPOINT, &query).await
}

// Endpoint substitution stays private to this module's tests; IPC cannot supply URLs or queries.
async fn run_at(
    runtime: &SearchRuntime,
    prepared: PreparedTest,
    endpoint: &str,
    query: &WebQuery,
) -> Result<SearchReport, String> {
    let PreparedTest {
        id,
        mut cancelled,
        key,
    } = prepared;
    let result = tokio::select! {
        biased;
        _ = &mut cancelled => Err("已取消搜索。已发送的查询无法撤回，应用不再处理其响应。".into()),
        result = tokio::time::timeout(REQUEST_TIMEOUT, send(endpoint, &key, query)) => result.unwrap_or_else(|_| Err("搜索请求超时，请稍后重试。".into())),
    };
    runtime.finish(id);
    result
}

#[cfg(test)]
mod tests;
