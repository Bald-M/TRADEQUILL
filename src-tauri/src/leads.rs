//! Lead search (#21): user-started public web search, a local candidate pool and
//! duplicate checks against existing customers.
//!
//! Search results are search-engine summaries only. Result pages are never fetched,
//! candidates never become customers automatically. An optional model may only fill the
//! search conditions (see `ai::generation::lead_query`); the query is always built here.
//!
//! The search service is used without result-storage rights (#17): results live in this
//! process only, are never written to SQLite and are gone after a restart. A saved
//! candidate keeps the user-confirmed name, its domain, the search target and the sources
//! the user verified and entered by hand.

pub mod evaluation;

use crate::search::{SearchReport, SearchResult, WebQuery};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicI64, Ordering},
        Mutex,
    },
};

/// Brave returns at most 20 web results per request.
const RESULTS_PER_SEARCH: usize = 20;
/// Searches held in memory per workspace; older ones are dropped.
const KEPT_SEARCHES: usize = 30;
const MAX_CANDIDATES: i64 = 2000;
const MAX_EXCLUSIONS: usize = 10;
const MAX_QUERY_CHARS: usize = 300;

/// Countries Brave Search accepts as a `country` filter. 【建议】首批范围，可扩充。
pub const COUNTRIES: [(&str, &str); 28] = [
    ("US", "United States"),
    ("GB", "United Kingdom"),
    ("DE", "Germany"),
    ("FR", "France"),
    ("IT", "Italy"),
    ("ES", "Spain"),
    ("NL", "Netherlands"),
    ("BE", "Belgium"),
    ("PL", "Poland"),
    ("SE", "Sweden"),
    ("DK", "Denmark"),
    ("NO", "Norway"),
    ("FI", "Finland"),
    ("AT", "Austria"),
    ("CH", "Switzerland"),
    ("PT", "Portugal"),
    ("CA", "Canada"),
    ("MX", "Mexico"),
    ("BR", "Brazil"),
    ("AU", "Australia"),
    ("NZ", "New Zealand"),
    ("JP", "Japan"),
    ("KR", "South Korea"),
    ("IN", "India"),
    ("SA", "Saudi Arabia"),
    ("TR", "Turkey"),
    ("ZA", "South Africa"),
    ("RU", "Russia"),
];

const FREE_MAIL: [&str; 24] = [
    "gmail.com",
    "hotmail.co.uk",
    "yahoo.co.uk",
    "outlook.de",
    "foxmail.com",
    "protonmail.com",
    "proton.me",
    "me.com",
    "msn.com",
    "googlemail.com",
    "yahoo.com",
    "hotmail.com",
    "outlook.com",
    "live.com",
    "icloud.com",
    "aol.com",
    "qq.com",
    "163.com",
    "126.com",
    "sina.com",
    "mail.ru",
    "yandex.ru",
    "gmx.de",
    "web.de",
];

/// Second-level public suffixes common in trade, so `acme.co.uk` is one site, not `co.uk`.
const SECOND_LEVEL: [&str; 16] = [
    "co.uk", "org.uk", "com.au", "com.cn", "co.jp", "com.br", "com.mx", "co.nz", "co.za", "com.tr",
    "co.kr", "com.sa", "co.in", "com.hk", "com.tw", "com.sg",
];

/// Platforms and directories list many companies; one of their results is not a company site.
const DIRECTORIES: [&str; 26] = [
    "linkedin.com",
    "facebook.com",
    "instagram.com",
    "youtube.com",
    "wikipedia.org",
    "alibaba.com",
    "aliexpress.com",
    "amazon.com",
    "amazon.de",
    "amazon.co.uk",
    "ebay.com",
    "made-in-china.com",
    "globalsources.com",
    "indiamart.com",
    "tradeindia.com",
    "yelp.com",
    "kompass.com",
    "europages.com",
    "europages.de",
    "dnb.com",
    "zoominfo.com",
    "crunchbase.com",
    "bloomberg.com",
    "panjiva.com",
    "importgenius.com",
    "volza.com",
];

const COMPANY_SUFFIXES: [&str; 16] = [
    "ltd",
    "limited",
    "co",
    "company",
    "inc",
    "llc",
    "gmbh",
    "corp",
    "corporation",
    "sa",
    "srl",
    "bv",
    "ag",
    "pty",
    "plc",
    "group",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum BuyerType {
    Any,
    Importer,
    Distributor,
    Wholesaler,
    Retailer,
    Manufacturer,
}

impl BuyerType {
    fn query_word(self) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::Importer => Some("importer"),
            Self::Distributor => Some("distributor"),
            Self::Wholesaler => Some("wholesaler"),
            Self::Retailer => Some("retailer"),
            Self::Manufacturer => Some("manufacturer"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Criteria {
    pub product: String,
    /// Empty means no country filter.
    pub country: String,
    pub buyer_type: BuyerType,
    pub exclusions: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchInput {
    pub criteria: Criteria,
    /// The query the user reviewed and possibly edited; sent as shown.
    pub query: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomerMatch {
    pub customer_id: i64,
    pub customer_name: String,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateStatus {
    Saved,
    Ignored,
}

impl CandidateStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Ignored => "ignored",
        }
    }

    fn parse(value: &str) -> Self {
        if value == "ignored" {
            Self::Ignored
        } else {
            Self::Saved
        }
    }
}

/// One source the user verified and added by hand (`retrieved_at` is the day they saw it).
/// `manual` is always true for stored sources: search results are never kept.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub title: String,
    pub url: String,
    pub description: String,
    pub retrieved_at: String,
    pub query: String,
    /// Left out when false, so evidence stored earlier keeps its fingerprint.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultGroup {
    pub domain: String,
    pub results: Vec<SearchResult>,
    pub customer_matches: Vec<CustomerMatch>,
    pub pool: Option<PoolState>,
    /// A platform or directory site: listed, but not savable as one company.
    pub directory: bool,
    /// Starting value for the name the user confirms: the first title as plain text.
    pub suggested_name: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PoolState {
    pub candidate_id: i64,
    pub status: CandidateStatus,
    /// Lead name; equal to the domain while no name has been confirmed.
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchView {
    pub id: i64,
    pub criteria: Criteria,
    pub query: String,
    pub retrieved_at: String,
    pub groups: Vec<ResultGroup>,
    pub omitted_results: usize,
    /// Results removed because they contain an exclusion word (see `excluded_by`).
    pub excluded_results: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSummary {
    pub id: i64,
    pub query: String,
    pub retrieved_at: String,
    pub domains: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: i64,
    pub domain: String,
    pub name: String,
    pub status: CandidateStatus,
    /// Every source the user added by hand, newest first.
    pub manual_sources: Vec<Evidence>,
    pub customer_matches: Vec<CustomerMatch>,
    /// Target of the search the lead was last saved from; evaluation targets are separate.
    pub search_profile: Option<Criteria>,
    pub created_at: String,
    pub updated_at: String,
}

/// One finished search, held in memory only.
#[derive(Debug, Clone)]
struct HeldSearch {
    id: i64,
    criteria: Criteria,
    query: String,
    retrieved_at: String,
    results: Vec<SearchResult>,
    omitted_results: usize,
    excluded_results: usize,
}

static NEXT_SEARCH: AtomicI64 = AtomicI64::new(1);
/// Newest last, per workspace directory.
static SEARCHES: Mutex<Vec<(PathBuf, HeldSearch)>> = Mutex::new(Vec::new());

fn held_searches() -> std::sync::MutexGuard<'static, Vec<(PathBuf, HeldSearch)>> {
    SEARCHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn hold(dir: &Path, search: HeldSearch) {
    let mut held = held_searches();
    held.push((dir.to_path_buf(), search));
    let mine = held.iter().filter(|(d, _)| d == dir).count();
    let mut excess = mine.saturating_sub(KEPT_SEARCHES);
    held.retain(|(d, _)| {
        let drop = d == dir && excess > 0;
        excess -= usize::from(drop);
        !drop
    });
}

fn held(dir: &Path, id: i64) -> Result<HeldSearch, String> {
    held_searches()
        .iter()
        .find(|(d, s)| d == dir && s.id == id)
        .map(|(_, s)| s.clone())
        .ok_or_else(|| "搜索结果只在本次运行中临时显示，已不可用，请重新搜索。".to_string())
}

pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE lead_searches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            criteria TEXT NOT NULL,
            query TEXT NOT NULL,
            retrieved_at TEXT NOT NULL,
            results TEXT NOT NULL
         );
         CREATE TABLE lead_candidates (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            domain TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            status TEXT NOT NULL CHECK (status IN ('saved','ignored')),
            evidence TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
            updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         );",
    )
}

/// schema 14: search results are no longer stored (#17). Saved searches are dropped, each
/// lead keeps the target of the newest search that found it, and only hand-added sources
/// stay. Evaluations citing search results and model briefs built from them are removed;
/// candidates, hand-added sources, reviews and customer links are kept.
pub(crate) fn migrate_without_search_results(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE lead_candidates ADD COLUMN search_profile TEXT;")?;
    let mut profiles: BTreeMap<String, String> = BTreeMap::new();
    {
        let mut statement =
            tx.prepare("SELECT criteria,results FROM lead_searches ORDER BY id DESC")?;
        let rows =
            statement.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (criteria, results) = row?;
            let Some(criteria) = serde_json::from_str::<Criteria>(&criteria)
                .ok()
                .and_then(|c| normalize_criteria(c).ok())
                .and_then(|c| serde_json::to_string(&c).ok())
            else {
                continue;
            };
            let urls = serde_json::from_str::<serde_json::Value>(&results)
                .ok()
                .and_then(|v| v.get("results").and_then(|r| r.as_array()).cloned())
                .unwrap_or_default();
            for url in urls
                .iter()
                .filter_map(|r| r.get("url").and_then(|u| u.as_str()))
            {
                if let Some(domain) = domain_of(url) {
                    profiles.entry(domain).or_insert_with(|| criteria.clone());
                }
            }
        }
    }
    let candidates: Vec<(i64, String, String)> = tx
        .prepare("SELECT id,domain,evidence FROM lead_candidates")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, domain, evidence) in candidates {
        let all: Vec<serde_json::Value> = serde_json::from_str(&evidence).unwrap_or_default();
        let had_search = all
            .iter()
            .any(|e| e.get("manual").and_then(|m| m.as_bool()) != Some(true));
        let kept: Vec<&serde_json::Value> = all
            .iter()
            .filter(|e| e.get("manual").and_then(|m| m.as_bool()) == Some(true))
            .collect();
        tx.execute(
            "UPDATE lead_candidates SET evidence=?1,search_profile=?2 WHERE id=?3",
            params![
                serde_json::to_string(&kept).unwrap_or_else(|_| "[]".into()),
                profiles.get(&domain),
                id
            ],
        )?;
        if had_search {
            tx.execute("DELETE FROM lead_evaluations WHERE candidate_id=?1", [id])?;
        }
    }
    tx.execute_batch(
        "DELETE FROM lead_briefs;
         DROP TABLE lead_searches;",
    )
}

fn db_error(error: rusqlite::Error) -> String {
    format!("本地线索保存或读取失败：{error}")
}

fn open(dir: PathBuf) -> Result<Connection, String> {
    crate::storage::open(dir)
}

fn clean(value: &str, label: &str, max: usize, required: bool) -> Result<String, String> {
    let value = value.trim();
    if (required && value.is_empty())
        || value.chars().count() > max
        || value.chars().any(char::is_control)
    {
        return Err(if required {
            format!("{label}不能为空，不能超过 {max} 字符或换行。")
        } else {
            format!("{label}不能超过 {max} 字符或换行。")
        });
    }
    Ok(value.to_string())
}

pub(crate) fn country_name(code: &str) -> Option<&'static str> {
    COUNTRIES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, name)| *name)
}

pub(crate) fn normalize_criteria(mut criteria: Criteria) -> Result<Criteria, String> {
    criteria.product = clean(&criteria.product, "产品或服务", 120, true)?;
    criteria.country = criteria.country.trim().to_uppercase();
    if !criteria.country.is_empty() && country_name(&criteria.country).is_none() {
        return Err("目标国家不在可搜索范围内。".into());
    }
    if criteria.exclusions.len() > MAX_EXCLUSIONS {
        return Err(format!("排除词最多 {MAX_EXCLUSIONS} 个。"));
    }
    criteria.exclusions = criteria
        .exclusions
        .iter()
        .map(|word| clean(word, "排除词", 40, false))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|word| !word.is_empty())
        .collect();
    Ok(criteria)
}

/// Deterministic query from the form; shown to the user before anything is sent.
pub fn build_query(criteria: Criteria) -> Result<String, String> {
    let criteria = normalize_criteria(criteria)?;
    let product = criteria.product.replace('"', "");
    if product.trim().is_empty() {
        return Err("产品或服务不能只有引号。".into());
    }
    let mut parts = vec![format!("\"{}\"", product.trim())];
    if let Some(word) = criteria.buyer_type.query_word() {
        parts.push(word.into());
    }
    if let Some(name) = country_name(&criteria.country) {
        parts.push(name.into());
    }
    for word in &criteria.exclusions {
        let word = word.replace('"', "");
        if !word.trim().is_empty() {
            parts.push(format!("-\"{}\"", word.trim()));
        }
    }
    let query = parts.join(" ");
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(format!(
            "生成的搜索语句超过 {MAX_QUERY_CHARS} 字符，请缩短产品描述或减少排除词。"
        ));
    }
    Ok(query)
}

/// Validates a reviewed search and turns it into the exact request the platform sends.
pub fn web_query(input: &SearchInput) -> Result<(Criteria, WebQuery), String> {
    let criteria = normalize_criteria(input.criteria.clone())?;
    let q = clean(&input.query, "搜索语句", MAX_QUERY_CHARS, true)?;
    Ok((
        criteria.clone(),
        WebQuery {
            q,
            count: RESULTS_PER_SEARCH,
            country: (!criteria.country.is_empty()).then(|| criteria.country.clone()),
            web_only: true,
        },
    ))
}

/// The registrable domain of a host: `shop.acme.com` → `acme.com`, `www.acme.co.uk` → `acme.co.uk`.
fn registrable(host: &str) -> String {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    let suffix_len = if labels.len() >= 3
        && SECOND_LEVEL.contains(&labels[labels.len() - 2..].join(".").as_str())
    {
        3
    } else {
        2
    };
    labels[labels.len().saturating_sub(suffix_len)..].join(".")
}

/// Whether a result link belongs to a platform or directory rather than one company.
pub(crate) fn is_directory(url: &str) -> bool {
    domain_of(url).is_some_and(|domain| DIRECTORIES.contains(&domain.as_str()))
}

/// One company site is one candidate, whichever subdomain the result came from.
pub(crate) fn domain_of(url: &str) -> Option<String> {
    Some(registrable(url::Url::parse(url).ok()?.host_str()?))
}

fn normalize_name(value: &str) -> String {
    value
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty() && !COMPANY_SUFFIXES.contains(word))
        .collect::<Vec<_>>()
        .join(" ")
}

struct CustomerRow {
    id: i64,
    name: String,
    company: String,
    email: String,
}

fn customers(conn: &Connection) -> Result<Vec<CustomerRow>, String> {
    conn.prepare("SELECT id,name,company,email FROM customers ORDER BY id")
        .map_err(db_error)?
        .query_map([], |r| {
            Ok(CustomerRow {
                id: r.get(0)?,
                name: r.get(1)?,
                company: r.get(2)?,
                email: r.get(3)?,
            })
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)
}

/// Possible duplicates with the reasons; never merges anything.
fn matches(customers: &[CustomerRow], domain: &str, titles: &[&str]) -> Vec<CustomerMatch> {
    // The company label of the registrable domain, letters and digits only: alpha-trading → alphatrading.
    let label: String = domain
        .split('.')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let titles: Vec<String> = titles.iter().map(|t| normalize_name(t)).collect();
    customers
        .iter()
        .filter_map(|customer| {
            let mut reasons = Vec::new();
            let email_domain = customer
                .email
                .rsplit_once('@')
                .map(|(_, d)| d.trim().to_lowercase())
                .unwrap_or_default();
            if !email_domain.is_empty()
                && !FREE_MAIL.contains(&email_domain.as_str())
                && registrable(&email_domain) == domain
            {
                reasons.push(format!("客户邮箱域名 {email_domain} 与网站一致"));
            }
            for (field, value) in [("公司", &customer.company), ("客户名称", &customer.name)]
            {
                let name = normalize_name(value);
                // A single given name ("Hans") says too little; one-word companies only match on the domain.
                let words = name.split(' ').count();
                if name.chars().count() < 3 || (field == "客户名称" && words < 2) {
                    continue;
                }
                if name.replace(' ', "") == label {
                    reasons.push(format!("{field}「{value}」与域名一致"));
                } else if words >= 2
                    && titles
                        .iter()
                        .any(|t| format!(" {t} ").contains(&format!(" {name} ")))
                {
                    reasons.push(format!("{field}「{value}」出现在搜索结果标题或线索名称中"));
                }
            }
            (!reasons.is_empty()).then(|| CustomerMatch {
                customer_id: customer.id,
                customer_name: if customer.company.is_empty() {
                    customer.name.clone()
                } else {
                    format!("{}（{}）", customer.company, customer.name)
                },
                reasons,
            })
        })
        .collect()
}

fn pool_state(conn: &Connection, domain: &str) -> Result<Option<PoolState>, String> {
    conn.query_row(
        "SELECT id,status,name FROM lead_candidates WHERE domain=?1",
        [domain],
        |r| {
            Ok(PoolState {
                candidate_id: r.get(0)?,
                status: CandidateStatus::parse(&r.get::<_, String>(1)?),
                name: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(db_error)
}

fn grouped(results: &[SearchResult]) -> BTreeMap<String, Vec<SearchResult>> {
    let mut groups: BTreeMap<String, Vec<SearchResult>> = BTreeMap::new();
    for result in results {
        if let Some(domain) = domain_of(&result.url) {
            groups.entry(domain).or_default().push(result.clone());
        }
    }
    groups
}

fn search_view(conn: &Connection, search: HeldSearch) -> Result<SearchView, String> {
    let HeldSearch {
        id,
        criteria,
        query,
        retrieved_at,
        results,
        omitted_results,
        excluded_results,
    } = search;
    let people = customers(conn)?;
    // Keep the search engine's order: groups appear where their first result appeared.
    let mut order: Vec<String> = Vec::new();
    for result in &results {
        if let Some(domain) = domain_of(&result.url) {
            if !order.contains(&domain) {
                order.push(domain);
            }
        }
    }
    let mut map = grouped(&results);
    let groups = order
        .into_iter()
        .map(|domain| {
            let rows = map.remove(&domain).unwrap_or_default();
            let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
            let suggested: String = rows
                .first()
                .map(|r| evaluation::plain_text(&r.title))
                .unwrap_or_default()
                .chars()
                .take(120)
                .collect();
            Ok(ResultGroup {
                customer_matches: matches(&people, &domain, &titles),
                suggested_name: if suggested.trim().is_empty() {
                    domain.clone()
                } else {
                    suggested.trim().to_string()
                },
                pool: pool_state(conn, &domain)?,
                directory: DIRECTORIES.contains(&domain.as_str()),
                results: rows,
                domain,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(SearchView {
        id,
        criteria,
        query,
        retrieved_at,
        groups,
        omitted_results,
        excluded_results,
    })
}

/// Whether a result's title, link host or summary contains an exclusion word.
///
/// Search engines do not reliably honour `-"word"` (Brave returned Amazon and eBay pages
/// for `-"amazon" -"ebay"` on 2026-12-08), so the platform applies the exclusions itself.
/// Matching is case-insensitive on the summary text without markup; the page is never fetched.
fn excluded_by(result: &SearchResult, exclusions: &[String]) -> bool {
    let host = url::Url::parse(&result.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_lowercase))
        .unwrap_or_default();
    let fields = [
        evaluation::plain_text(&result.title).to_lowercase(),
        host,
        evaluation::plain_text(&result.description).to_lowercase(),
    ];
    exclusions.iter().any(|word| {
        // Same form as the word in the query: quotes removed, surrounding space trimmed.
        let word = word.replace('"', "").trim().to_lowercase();
        !word.is_empty() && fields.iter().any(|field| field.contains(&word))
    })
}

/// Holds a finished search in memory and returns it with duplicate checks.
/// Results containing an exclusion word are dropped here and only counted.
pub fn record_search(
    dir: PathBuf,
    criteria: Criteria,
    query: String,
    report: SearchReport,
) -> Result<SearchView, String> {
    let total = report.results.len();
    let results: Vec<SearchResult> = report
        .results
        .into_iter()
        .filter(|result| !excluded_by(result, &criteria.exclusions))
        .collect();
    let search = HeldSearch {
        id: NEXT_SEARCH.fetch_add(1, Ordering::Relaxed),
        excluded_results: total - results.len(),
        criteria,
        query,
        retrieved_at: report.retrieved_at,
        results,
        omitted_results: report.omitted_results,
    };
    let view = search_view(&open(dir.clone())?, search.clone())?;
    hold(&dir, search);
    Ok(view)
}

/// Searches of this run, newest first; nothing survives a restart.
pub fn list_searches(dir: PathBuf) -> Result<Vec<SearchSummary>, String> {
    Ok(held_searches()
        .iter()
        .rev()
        .filter(|(d, _)| *d == dir)
        .map(|(_, s)| SearchSummary {
            id: s.id,
            query: s.query.clone(),
            retrieved_at: s.retrieved_at.clone(),
            domains: grouped(&s.results).len(),
        })
        .collect())
}

pub fn get_search(dir: PathBuf, id: i64) -> Result<SearchView, String> {
    let search = held(&dir, id)?;
    search_view(&open(dir)?, search)
}

/// Saves or ignores one domain from a search. Only the user-confirmed name, the domain
/// and the search target are written; the search results themselves are not.
pub fn mark_candidate(
    dir: PathBuf,
    search_id: i64,
    domain: String,
    status: CandidateStatus,
    name: Option<String>,
) -> Result<Candidate, String> {
    let search = held(&dir, search_id)?;
    let mut conn = open(dir)?;
    let tx = conn.transaction().map_err(db_error)?;
    let view = search_view(&tx, search)?;
    let group = view
        .groups
        .iter()
        .find(|g| g.domain == domain)
        .ok_or("该网站不在这次搜索结果中。")?;
    if group.directory {
        return Err(
            "这是平台或目录网站，不能作为单个企业保存；请从具体企业的官网结果保存。".into(),
        );
    }
    let profile = serde_json::to_string(&normalize_criteria(view.criteria.clone())?)
        .map_err(|_| "无法保存线索。")?;
    let id = match group.pool.clone() {
        // Ignoring keeps the target the lead was saved with; saving takes this search's.
        Some(pool) if status == CandidateStatus::Ignored => {
            tx.execute(
                "UPDATE lead_candidates SET status=?1,
                 updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2",
                params![status.as_str(), pool.candidate_id],
            )
            .map_err(db_error)?;
            pool.candidate_id
        }
        Some(pool) => {
            let name = confirmed_name(pool.name, &domain, name)?;
            tx.execute(
                "UPDATE lead_candidates SET status=?1,search_profile=?2,name=?3,
                 updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?4",
                params![status.as_str(), profile, name, pool.candidate_id],
            )
            .map_err(db_error)?;
            pool.candidate_id
        }
        None => {
            let count: i64 = tx
                .query_row("SELECT count(*) FROM lead_candidates", [], |r| r.get(0))
                .map_err(db_error)?;
            if count >= MAX_CANDIDATES {
                return Err("线索池已达 2000 个上限，请先整理不需要的线索。".into());
            }
            let name = match (name, status) {
                (Some(name), _) => clean(&name, "企业名称", 120, true)?,
                (None, CandidateStatus::Ignored) => domain.clone(),
                (None, CandidateStatus::Saved) => return Err("请先确认企业名称。".into()),
            };
            tx.execute(
                "INSERT INTO lead_candidates(domain,name,status,evidence,search_profile)
                 VALUES(?1,?2,?3,'[]',?4)",
                params![domain, name, status.as_str(), profile],
            )
            .map_err(db_error)?;
            tx.last_insert_rowid()
        }
    };
    let candidate = read_candidate(&tx, id)?;
    tx.commit().map_err(db_error)?;
    Ok(candidate)
}

/// A site first ignored is named after its domain; saving it needs a name the user
/// confirms. A name already confirmed is kept.
fn confirmed_name(stored: String, domain: &str, name: Option<String>) -> Result<String, String> {
    match name {
        _ if stored != domain => Ok(stored),
        Some(name) => clean(&name, "企业名称", 120, true),
        None => Err("请先确认企业名称。".into()),
    }
}

pub fn set_candidate_status(
    dir: PathBuf,
    id: i64,
    status: CandidateStatus,
    name: Option<String>,
) -> Result<Candidate, String> {
    let conn = open(dir)?;
    let (stored, domain): (String, String) = conn
        .query_row(
            "SELECT name,domain FROM lead_candidates WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("线索不存在，请刷新。")?;
    let name = match status {
        CandidateStatus::Saved => confirmed_name(stored, &domain, name)?,
        CandidateStatus::Ignored => stored,
    };
    conn.execute(
        "UPDATE lead_candidates SET status=?1,name=?2,
         updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?3",
        params![status.as_str(), name, id],
    )
    .map_err(db_error)?;
    read_candidate(&conn, id)
}

fn read_candidate(conn: &Connection, id: i64) -> Result<Candidate, String> {
    let people = customers(conn)?;
    conn.query_row(
        "SELECT id,domain,name,status,evidence,created_at,updated_at,search_profile
         FROM lead_candidates WHERE id=?1",
        [id],
        |r| candidate_row(r, &people),
    )
    .optional()
    .map_err(db_error)?
    .ok_or_else(|| "线索不存在，请刷新。".to_string())
}

fn candidate_row(r: &rusqlite::Row<'_>, people: &[CustomerRow]) -> rusqlite::Result<Candidate> {
    let domain: String = r.get(1)?;
    let name: String = r.get(2)?;
    let mut manual_sources: Vec<Evidence> =
        serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default();
    manual_sources.retain(|e| e.manual);
    manual_sources.reverse();
    // The confirmed name; a source's label may name a directory, not the company.
    let customer_matches = matches(people, &domain, &[name.as_str()]);
    Ok(Candidate {
        id: r.get(0)?,
        customer_matches,
        search_profile: r
            .get::<_, Option<String>>(7)?
            .and_then(|p| serde_json::from_str(&p).ok()),
        manual_sources,
        domain,
        name,
        status: CandidateStatus::parse(&r.get::<_, String>(3)?),
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
    })
}

pub fn list_candidates(dir: PathBuf) -> Result<Vec<Candidate>, String> {
    let conn = open(dir)?;
    let people = customers(&conn)?;
    let mut statement = conn
        .prepare(
            "SELECT id,domain,name,status,evidence,created_at,updated_at,search_profile
             FROM lead_candidates ORDER BY updated_at DESC,id DESC",
        )
        .map_err(db_error)?;
    let rows = statement
        .query_map([], |r| candidate_row(r, &people))
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error);
    rows
}

#[cfg(test)]
mod tests;
