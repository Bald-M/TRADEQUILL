//! Reads one public web page the user chose, as plain text (#18).
//!
//! Off by default and only on an explicit action. Only https pages on public addresses are
//! read: every host is resolved first, all its addresses must be public, and the connection
//! is pinned to the checked addresses, so neither a redirect nor a changed DNS answer can
//! reach this computer or its network. No cookies, credentials or scripts are involved.

use std::{
    cell::RefCell,
    collections::HashSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::Path,
    sync::Mutex,
    time::Duration,
};

use html5ever::tokenizer::{BufferQueue, Token, TokenSink, TokenSinkResult, Tokenizer};
use serde::Serialize;
use tokio::sync::oneshot;

const MAX_BYTES: usize = 1024 * 1024;
pub const MAX_TEXT_CHARS: usize = 30_000;
const MAX_REDIRECTS: usize = 3;
const MAX_URL: usize = 2048;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_QUEUED_CANCELLATIONS: usize = 128;

/// A page as plain text. `url` is the address actually read, after same-site redirects.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub url: String,
    pub title: String,
    pub text: String,
    pub truncated: bool,
    pub retrieved_at: String,
}

#[derive(Default)]
struct State {
    next_id: u64,
    active: Option<(u64, String, oneshot::Sender<()>)>,
    /// A cancel IPC may run before the read's blocking preparation task.
    cancelled_before_start: HashSet<String>,
    /// Never evict an unconsumed cancellation and accidentally let its read start.
    cancellation_overflow: bool,
}

/// One page at a time; changing the setting cancels it.
#[derive(Default)]
pub struct PageRuntime(Mutex<State>);

pub struct Prepared {
    id: u64,
    cancelled: oneshot::Receiver<()>,
}

const BUSY: &str = "网页读取状态不可用。";
const CANCELLED: &str = "已取消读取网页。";

/// A page that was read but not yet committed; see [`PageRuntime::complete`].
#[derive(Debug)]
pub struct Read {
    id: u64,
    page: Page,
}

impl Read {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn page(&self) -> &Page {
        &self.page
    }
}

impl PageRuntime {
    /// UI cancellation belongs to one request; settings changes intentionally cancel any read.
    pub fn cancel(&self, request_id: Option<&str>) -> Result<bool, String> {
        let mut state = self.0.lock().map_err(|_| BUSY)?;
        if let Some(expected) = request_id {
            check_request_id(expected)?;
            if !state
                .active
                .as_ref()
                .is_some_and(|(_, actual, _)| expected == actual)
            {
                if state.cancelled_before_start.len() < MAX_QUEUED_CANCELLATIONS {
                    state.cancelled_before_start.insert(expected.to_string());
                } else if !state.cancelled_before_start.contains(expected) {
                    state.cancellation_overflow = true;
                }
                return Ok(true);
            }
        }
        Ok(state.active.take().is_some_and(|(_, _, tx)| {
            let _ = tx.send(());
            true
        }))
    }

    /// Checks the setting before anything is resolved or sent.
    pub fn prepare(&self, dir: &Path, request_id: &str) -> Result<Prepared, String> {
        check_request_id(request_id)?;
        let mut state = self.0.lock().map_err(|_| BUSY)?;
        if state.cancelled_before_start.remove(request_id) {
            return Err(CANCELLED.into());
        }
        if state.cancellation_overflow {
            return Err("网页取消请求积压过多，已停止新读取。请重启应用后重试。".into());
        }
        if state.active.is_some() {
            return Err("已有网页正在读取，请等待完成或先取消。".into());
        }
        if !crate::search::load_settings(dir)?.read_pages {
            return Err("网页读取未启用，未访问任何网址。请在设置中启用。".into());
        }
        let id = state.next_id;
        state.next_id = state.next_id.wrapping_add(1);
        let (tx, cancelled) = oneshot::channel();
        state.active = Some((id, request_id.to_string(), tx));
        Ok(Prepared { id, cancelled })
    }

    /// Linearizes cancellation with the final database commit, after all staging work.
    pub fn complete<T>(
        &self,
        read: &Read,
        commit: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let mut state = self.0.lock().map_err(|_| BUSY)?;
        if !state
            .active
            .as_ref()
            .is_some_and(|(id, _, _)| *id == read.id)
        {
            return Err(CANCELLED.into());
        }
        let result = commit();
        state.active = None;
        result
    }

    pub(crate) fn finish(&self, id: u64) {
        if let Ok(mut state) = self.0.lock() {
            if state.active.as_ref().is_some_and(|(a, _, _)| *a == id) {
                state.active = None;
            }
        }
    }
}

fn check_request_id(request_id: &str) -> Result<(), String> {
    if request_id.is_empty()
        || request_id.len() > 100
        || !request_id.is_ascii()
        || request_id.chars().any(char::is_control)
    {
        return Err("网页请求编号无效，请重新发起读取。".into());
    }
    Ok(())
}

/// What may be reached. Tests substitute a local server; IPC cannot.
struct Policy {
    scheme: &'static str,
    port: u16,
    public: fn(IpAddr) -> bool,
    /// Test servers stand in for DNS.
    resolve: Option<SocketAddr>,
}

const PUBLIC_WEB: Policy = Policy {
    scheme: "https",
    port: 443,
    public: is_public,
    resolve: None,
};

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // Global unicast only, which excludes loopback, local, mapped and NAT64 addresses;
    // within it, not protocol assignments, documentation or 6to4 (which embeds IPv4).
    (0x2000..=0x3fff).contains(&s[0])
        && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
        && s[0] != 0x2002
        && !(s[0] == 0x3fff && s[1] < 0x1000)
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

/// A public page address: https on the default port, a real domain, nothing secret in it.
fn check_url(value: &str, policy: &Policy) -> Result<url::Url, String> {
    let invalid = "网址无效：只支持公开网站的完整 https 地址，不含账号密码和端口。";
    let too_long = format!("网址不能超过 {MAX_URL} 字符。");
    if value.len() > MAX_URL {
        return Err(too_long);
    }
    let mut url = url::Url::parse(value.trim()).map_err(|_| invalid)?;
    // Encoding can lengthen it; a citation's source is limited to the same length.
    if url.as_str().len() > MAX_URL {
        return Err(too_long);
    }
    let host = match url.host() {
        Some(url::Host::Domain(host)) => host,
        _ => return Err(invalid.into()),
    };
    let reserved = [
        ".localhost",
        ".local",
        ".internal",
        ".lan",
        ".home",
        ".corp",
        ".intranet",
        ".arpa",
    ];
    if url.scheme() != policy.scheme
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port_or_known_default() != Some(policy.port)
        || !host.contains('.')
        || host.ends_with('.')
        || reserved.iter().any(|suffix| host.ends_with(suffix))
    {
        return Err(invalid.into());
    }
    url.set_fragment(None);
    Ok(url)
}

async fn resolve(url: &url::Url, policy: &Policy) -> Result<Vec<SocketAddr>, String> {
    let host = url.host_str().unwrap_or_default();
    let addrs: Vec<SocketAddr> = match policy.resolve {
        Some(addr) => vec![addr],
        None => tokio::net::lookup_host((host, policy.port))
            .await
            .map_err(|_| "无法解析网站地址，请检查网址和网络。")?
            .collect(),
    };
    if addrs.is_empty() {
        return Err("无法解析网站地址，请检查网址和网络。".into());
    }
    if addrs.iter().any(|a| !(policy.public)(a.ip())) {
        return Err(
            "该网站解析到本机、内网或保留地址，已拒绝访问。代理软件的虚拟 DNS（fake-ip）也会出现这种情况。"
                .into(),
        );
    }
    Ok(addrs)
}

fn transport_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "读取网页超时，请稍后重试或手动填写材料。".into()
    } else {
        "无法连接该网站，请检查网址和网络，或手动填写材料。".into()
    }
}

fn status_error(code: u16) -> String {
    let message = match code {
        401 | 403 => "网站拒绝访问（可能需要登录或人机验证），应用不会绕过",
        404 | 410 => "网页不存在或已删除",
        429 => "网站限制了访问频率，请稍后重试",
        500..=599 => "网站暂时不可用",
        _ => "网站没有返回网页",
    };
    format!("{message}（HTTP {code}）。可手动填写材料。")
}

/// The `charset` in a content type or at the start of the page; UTF-8 otherwise.
fn decode(body: &[u8], content_type: &str) -> String {
    let label = |text: &str| {
        let lower = text.to_ascii_lowercase();
        let rest = lower.split("charset").nth(1)?.trim_start();
        let rest = rest.strip_prefix('=')?.trim_start_matches([' ', '"', '\'']);
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || "-_:.".contains(c)))
            .unwrap_or(rest.len());
        encoding_rs::Encoding::for_label(&rest.as_bytes()[..end])
    };
    let head = String::from_utf8_lossy(&body[..body.len().min(1024)]).into_owned();
    let encoding = label(content_type)
        .or_else(|| label(&head))
        .unwrap_or(encoding_rs::UTF_8);
    // A byte order mark wins over any label.
    encoding.decode(body).0.into_owned()
}

/// Text characters only, with character references such as `&amp;` decoded by the
/// HTML tokenizer. Markup never reaches it, so it never collects attributes.
#[derive(Default)]
struct Chars(RefCell<String>);

impl TokenSink for Chars {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        if let Token::CharacterTokens(text) = token {
            self.0.borrow_mut().push_str(&text);
        }
        TokenSinkResult::Continue
    }
}

/// Decodes character references in text that contains no markup.
fn decode_refs(text: &str) -> String {
    let input = BufferQueue::default();
    input.push_back(text.replace('<', "&lt;").as_str().into());
    let tokenizer = Tokenizer::new(Chars::default(), Default::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.into_inner()
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "br"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "option"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "tr"
            | "ul"
    )
}

/// Elements whose content is text up to their own end tag, not markup.
const RAW_TEXT: [&str; 8] = [
    "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes",
];

/// Splits a page into its title and visible text in one linear pass. Tags, attributes,
/// comments, scripts and styles are dropped; nothing is executed. Tags are read the way
/// browsers tokenize them, but a mistake here only costs text, never safety.
fn strip_markup(source: &str) -> (String, String) {
    let lower = source.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let (mut title, mut body) = (None::<String>, String::new());
    let mut text_from = 0;
    let mut i = 0;
    // Every slice starts or ends at an ASCII byte, which is always a character boundary.
    let flush = |body: &mut String, from: usize, to: usize| body.push_str(&source[from..to]);
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let next = bytes.get(i + 1).copied();
        let end_tag = next == Some(b'/');
        let name_at = i + 1 + usize::from(end_tag);
        let is_tag = bytes.get(name_at).is_some_and(u8::is_ascii_alphabetic);
        if !is_tag && !matches!(next, Some(b'!' | b'?' | b'/')) {
            // A lone "<" is text.
            i += 1;
            continue;
        }
        flush(&mut body, text_from, i);
        if lower[i..].starts_with("<!--") {
            // "<!-->" and "<!--->" are empty comments, as browsers read them.
            i = if lower[i..].starts_with("<!-->") {
                i + 5
            } else if lower[i..].starts_with("<!--->") {
                i + 6
            } else {
                lower[i + 4..]
                    .find("-->")
                    .map_or(bytes.len(), |at| i + 4 + at + 3)
            };
            text_from = i;
            continue;
        }
        if !is_tag {
            // "<!doctype", "<?xml", "</ >" and the like end at the next ">".
            i = lower[i..].find('>').map_or(bytes.len(), |at| i + at + 1);
            text_from = i;
            continue;
        }
        let name_end = (name_at..bytes.len())
            .find(|&j| {
                matches!(
                    bytes[j],
                    b'\t' | b'\n' | b'\x0c' | b'\r' | b' ' | b'/' | b'>'
                )
            })
            .unwrap_or(bytes.len());
        let name = &lower[name_at..name_end];
        // Attributes: a quote opens a value only right after "=", as in the tokenizer.
        let mut j = name_end;
        let mut after_equals = false;
        let mut quote = None;
        while j < bytes.len() {
            let b = bytes[j];
            match quote {
                Some(q) if b == q => quote = None,
                Some(_) => {}
                None if b == b'>' => break,
                None if after_equals && (b == b'"' || b == b'\'') => quote = Some(b),
                None if b == b'=' => {
                    after_equals = true;
                    j += 1;
                    continue;
                }
                None if b.is_ascii_whitespace() && after_equals => {
                    j += 1;
                    continue;
                }
                None => {}
            }
            after_equals = false;
            j += 1;
        }
        i = (j + 1).min(bytes.len());
        text_from = i;
        if is_block(name) {
            body.push('\n');
        } else if matches!(name, "td" | "th") {
            body.push(' ');
        }
        if end_tag || !RAW_TEXT.contains(&name) {
            continue;
        }
        // Raw text runs to "</name" followed by a space, "/" or ">", or to the end.
        let close = format!("</{name}");
        let mut from = i;
        let content_end = loop {
            match lower[from..].find(&close) {
                None => break bytes.len(),
                Some(at) => {
                    let after = bytes.get(from + at + close.len()).copied();
                    if after.is_none_or(|b| b.is_ascii_whitespace() || b == b'/' || b == b'>') {
                        break from + at;
                    }
                    from += at + close.len();
                }
            }
        };
        // Only the page's first title; SVG images carry titles of their own.
        if name == "title" && title.as_deref().is_none_or(|t| t.trim().is_empty()) {
            title = Some(source[i..content_end].to_string());
        }
        i = content_end;
        text_from = i;
    }
    flush(&mut body, text_from, bytes.len());
    (title.unwrap_or_default(), body)
}

/// Invisible and direction-changing characters, which could disguise a title.
fn is_hidden(c: char) -> bool {
    matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
        | '\u{FFF9}'..='\u{FFFB}')
}

fn one_line(text: &str) -> String {
    let text: String = text.chars().filter(|c| !is_hidden(*c)).collect();
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Plain lines of text; scripts, styles and markup are dropped, nothing is executed.
fn extract(source: &str, html: bool) -> (String, String, bool) {
    let (title, body) = if html {
        let (title, body) = strip_markup(source);
        (decode_refs(&title), decode_refs(&body))
    } else {
        (String::new(), source.to_string())
    };
    let lines = body
        .lines()
        .map(one_line)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let truncated = lines.chars().count() > MAX_TEXT_CHARS;
    let text = lines.chars().take(MAX_TEXT_CHARS).collect();
    let title = one_line(&title).chars().take(300).collect();
    (title, text, truncated)
}

enum Step {
    Page(Page),
    Redirect(url::Url),
}

async fn step(url: &url::Url, policy: &Policy) -> Result<Step, String> {
    let addrs = resolve(url, policy).await?;
    let host = url.host_str().unwrap_or_default();
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .resolve_to_addrs(host, &addrs)
        .connect_timeout(Duration::from_secs(10))
        .timeout(TIMEOUT)
        .build()
        .map_err(|_| "无法初始化网页读取。")?;
    let mut response = client
        .get(url.clone())
        .header("User-Agent", "Mozilla/5.0 (compatible; TradeQuill)")
        .header("Accept", "text/html,application/xhtml+xml,text/plain")
        .send()
        .await
        .map_err(transport_error)?;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let status = response.status();
    if status.is_redirection() {
        let next = url
            .join(&header("location"))
            .map_err(|_| "网站返回了无效的跳转地址。")?;
        return Ok(Step::Redirect(next));
    }
    if !status.is_success() {
        return Err(status_error(status.as_u16()));
    }
    let content_type = header("content-type");
    let kind = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let html = matches!(kind.as_str(), "text/html" | "application/xhtml+xml");
    if !html && kind != "text/plain" {
        return Err("该地址不是网页或纯文本，未读取。文件请下载核对后导入产品资料。".into());
    }
    let too_large = "网页超过 1 MiB 上限，已停止读取。可手动填写材料。";
    if response
        .content_length()
        .is_some_and(|len| len > MAX_BYTES as u64)
    {
        return Err(too_large.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err(too_large.into());
        }
        body.extend_from_slice(&chunk);
    }
    // Off the async threads, so the time limit and cancelling still apply.
    let (title, text, truncated) =
        tauri::async_runtime::spawn_blocking(move || extract(&decode(&body, &content_type), html))
            .await
            .map_err(|_| "无法解析网页。".to_string())?;
    if text.is_empty() {
        return Err(
            "网页没有可读取的文字（可能需要登录，或内容由脚本生成）。可手动填写材料。".into(),
        );
    }
    Ok(Step::Page(Page {
        url: url.to_string(),
        title,
        text,
        truncated,
        retrieved_at: chrono::Utc::now().to_rfc3339(),
    }))
}

async fn fetch(address: &str, policy: &Policy) -> Result<Page, String> {
    let mut url = check_url(address, policy)?;
    for _ in 0..=MAX_REDIRECTS {
        match step(&url, policy).await? {
            Step::Page(page) => return Ok(page),
            Step::Redirect(next) => {
                let next = check_url(next.as_str(), policy)
                    .map_err(|_| "网站跳转到不支持的地址，已停止读取。".to_string())?;
                // Same host only: shared hosting puts different owners under one domain.
                let host = |u: &url::Url| {
                    let h = u.host_str().unwrap_or_default();
                    h.strip_prefix("www.").unwrap_or(h).to_string()
                };
                if host(&next) != host(&url) {
                    return Err(format!(
                        "网站跳转到另一个网站（{}），已停止读取。如需读取，请核对后直接填写该网站的网址。",
                        next.host_str().unwrap_or_default()
                    ));
                }
                url = next;
            }
        }
    }
    Err(format!("网站跳转超过 {MAX_REDIRECTS} 次，已停止读取。"))
}

/// Reads the page the user asked for, within one overall time limit. Pass the result to
/// [`crate::catalog::competitors::pages::record_read`] so cancellation remains active through storage preparation.
pub async fn read(
    runtime: &PageRuntime,
    prepared: Prepared,
    address: &str,
) -> Result<Read, String> {
    read_with(runtime, prepared, address, &PUBLIC_WEB).await
}

async fn read_with(
    runtime: &PageRuntime,
    prepared: Prepared,
    address: &str,
    policy: &Policy,
) -> Result<Read, String> {
    let Prepared { id, mut cancelled } = prepared;
    let result = tokio::select! {
        biased;
        _ = &mut cancelled => Err(CANCELLED.into()),
        result = tokio::time::timeout(TIMEOUT, fetch(address, policy)) => {
            result.unwrap_or_else(|_| Err("读取网页超时，请稍后重试或手动填写材料。".into()))
        }
    };
    match result {
        // Still active through storage staging; cancellation is checked again at commit.
        Ok(page) => Ok(Read { id, page }),
        Err(error) => {
            runtime.finish(id);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests;
