//! Reads one public web page the user chose, as plain text (#18).
//!
//! Off by default and only on an explicit action. Only https pages on public addresses are
//! read: every host is resolved first, all its addresses must be public, and the connection
//! is pinned to the checked addresses, so neither a redirect nor a changed DNS answer can
//! reach this computer or its network. No cookies, credentials or scripts are involved.

use std::{
    cell::RefCell,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::Path,
    sync::Mutex,
    time::Duration,
};

use html5ever::tokenizer::{
    states::RawKind, BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer,
};
use serde::Serialize;
use tokio::sync::oneshot;

const MAX_BYTES: usize = 1024 * 1024;
pub const MAX_TEXT_CHARS: usize = 30_000;
const MAX_REDIRECTS: usize = 3;
const MAX_URL: usize = 2048;
const TIMEOUT: Duration = Duration::from_secs(20);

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
    active: Option<(u64, oneshot::Sender<()>)>,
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
/// A start tag this long is an attack on the parser, whose attribute check is quadratic.
const MAX_TAG_BYTES: usize = 64 * 1024;

/// A page that was read but not yet handed over; see [`PageRuntime::complete`].
#[derive(Debug)]
pub struct Read {
    id: u64,
    page: Page,
}

impl PageRuntime {
    pub fn cancel(&self) -> Result<bool, String> {
        let mut state = self.0.lock().map_err(|_| BUSY)?;
        // A read that already finished is dropped by `complete`, so this still counts.
        Ok(state.active.take().is_some_and(|(_, tx)| {
            let _ = tx.send(());
            true
        }))
    }

    /// Checks the setting before anything is resolved or sent.
    pub fn prepare(&self, dir: &Path) -> Result<Prepared, String> {
        let mut state = self.0.lock().map_err(|_| BUSY)?;
        if state.active.is_some() {
            return Err("已有网页正在读取，请等待完成或先取消。".into());
        }
        if !crate::search::load_settings(dir)?.read_pages {
            return Err("网页读取未启用，未访问任何网址。请在设置中启用。".into());
        }
        let id = state.next_id;
        state.next_id = state.next_id.wrapping_add(1);
        let (tx, cancelled) = oneshot::channel();
        state.active = Some((id, tx));
        Ok(Prepared { id, cancelled })
    }

    /// Hands over a finished read for saving; a read cancelled meanwhile is dropped.
    pub fn complete(&self, read: Read) -> Result<Page, String> {
        let mut state = self.0.lock().map_err(|_| BUSY)?;
        if !state.active.as_ref().is_some_and(|(a, _)| *a == read.id) {
            return Err(CANCELLED.into());
        }
        state.active = None;
        Ok(read.page)
    }

    fn finish(&self, id: u64) {
        if let Ok(mut state) = self.0.lock() {
            if state.active.as_ref().is_some_and(|(a, _)| *a == id) {
                state.active = None;
            }
        }
    }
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

#[derive(Default)]
struct Text {
    title: RefCell<String>,
    body: RefCell<String>,
    in_title: RefCell<bool>,
    /// The raw-text element being skipped, if any.
    skipping: RefCell<Option<String>>,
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

impl Text {
    fn tag(&self, tag: &Tag) -> TokenSinkResult<()> {
        let name: &str = &tag.name;
        if tag.kind == TagKind::EndTag {
            if self.skipping.borrow().as_deref() == Some(name) {
                *self.skipping.borrow_mut() = None;
            }
            if name == "title" {
                *self.in_title.borrow_mut() = false;
            }
        } else {
            let raw = match name {
                "script" => Some(RawKind::ScriptData),
                "style" | "xmp" | "iframe" | "noembed" | "noframes" => Some(RawKind::Rawtext),
                "textarea" => Some(RawKind::Rcdata),
                _ => None,
            };
            if let Some(kind) = raw {
                *self.skipping.borrow_mut() = Some(name.to_string());
                return TokenSinkResult::RawData(kind);
            }
            // Only the page's first title; SVG images carry titles of their own.
            if name == "title" && self.title.borrow().is_empty() {
                *self.in_title.borrow_mut() = true;
                return TokenSinkResult::RawData(RawKind::Rcdata);
            }
        }
        if is_block(name) {
            self.body.borrow_mut().push('\n');
        } else if matches!(name, "td" | "th") {
            self.body.borrow_mut().push(' ');
        }
        TokenSinkResult::Continue
    }
}

impl TokenSink for Text {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => return self.tag(&tag),
            Token::CharacterTokens(text) if self.skipping.borrow().is_none() => {
                let target = if *self.in_title.borrow() {
                    &self.title
                } else {
                    &self.body
                };
                target.borrow_mut().push_str(&text);
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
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

/// Whether a start tag runs on for longer than any real page needs. Quoted attribute
/// values may hold ">", so quotes are followed; script and style contents are skipped as
/// the parser skips them. Linear in the input.
fn has_huge_tag(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' || !bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        let start = i;
        let mut quote = None;
        let end = loop {
            i += 1;
            if i - start > MAX_TAG_BYTES {
                return true;
            }
            match (quote, bytes.get(i)) {
                (_, None) => return false,
                (Some(q), Some(&b)) if b == q => quote = None,
                (Some(_), _) => {}
                (None, Some(&b)) if b == b'"' || b == b'\'' => quote = Some(b),
                (None, Some(b'>')) => break i,
                _ => {}
            }
        };
        let name: String = lower[start + 1..end]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        i = end + 1;
        if matches!(
            name.as_str(),
            "script" | "style" | "textarea" | "title" | "xmp" | "iframe" | "noembed" | "noframes"
        ) {
            match lower[i..].find(&format!("</{name}")) {
                Some(at) => i += at,
                None => return false,
            }
        }
    }
    false
}

/// Plain lines of text; scripts, styles and markup are dropped, nothing is executed.
fn extract(source: &str, html: bool) -> Result<(String, String, bool), String> {
    if html && has_huge_tag(source) {
        return Err("网页结构异常（单个标签过长），已停止读取。可手动填写材料。".into());
    }
    let (title, body) = if html {
        let input = BufferQueue::default();
        input.push_back(source.into());
        let tokenizer = Tokenizer::new(Text::default(), Default::default());
        let _ = tokenizer.feed(&input);
        tokenizer.end();
        let sink = tokenizer.sink;
        (sink.title.into_inner(), sink.body.into_inner())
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
    Ok((title, text, truncated))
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
            .map_err(|_| "无法解析网页。".to_string())??;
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
/// [`PageRuntime::complete`] before saving it.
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
        // Still active until handed over, so a cancel before saving drops it.
        Ok(page) => Ok(Read { id, page }),
        Err(error) => {
            runtime.finish(id);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests;
