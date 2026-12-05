//! Lead search (#21): user-started public web search, a local candidate pool and
//! duplicate checks against existing customers.
//!
//! Search results are search-engine summaries only. Result pages are never fetched,
//! candidates never become customers automatically. An optional model may only fill the
//! search conditions (see `ai::generation::lead_query`); the query is always built here.

pub mod evaluation;

use crate::search::{SearchReport, SearchResult, WebQuery};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

/// Brave returns at most 20 web results per request.
const RESULTS_PER_SEARCH: usize = 20;
/// Search snapshots are a cache; saved candidates keep their own evidence copy.
const KEPT_SEARCHES: i64 = 30;
const MAX_CANDIDATES: i64 = 2000;
const MAX_EXCLUSIONS: usize = 10;
const MAX_QUERY_CHARS: usize = 300;
/// Sources returned per candidate in lists; the rest stay stored.
const LISTED_EVIDENCE: usize = 3;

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

/// One source kept as evidence: a search-result line with the time it was found, or a
/// source the user added by hand (`manual`; `retrieved_at` is the day they saw it).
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
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PoolState {
    pub candidate_id: i64,
    pub status: CandidateStatus,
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
    /// The newest few search sources, newest first; `evidence_count` is the full number kept.
    pub evidence: Vec<Evidence>,
    pub evidence_count: usize,
    /// Every source the user added by hand, newest first.
    pub manual_sources: Vec<Evidence>,
    pub customer_matches: Vec<CustomerMatch>,
    /// Newest retained search target; evaluation targets are stored separately.
    pub search_profile: Option<Criteria>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredResults {
    results: Vec<StoredResult>,
    omitted_results: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredResult {
    title: String,
    url: String,
    description: String,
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
                    reasons.push(format!("{field}「{value}」出现在搜索结果标题中"));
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
        "SELECT id,status FROM lead_candidates WHERE domain=?1",
        [domain],
        |r| {
            Ok(PoolState {
                candidate_id: r.get(0)?,
                status: CandidateStatus::parse(&r.get::<_, String>(1)?),
            })
        },
    )
    .optional()
    .map_err(db_error)
}

fn grouped(results: &[StoredResult]) -> BTreeMap<String, Vec<StoredResult>> {
    let mut groups: BTreeMap<String, Vec<StoredResult>> = BTreeMap::new();
    for result in results {
        if let Some(domain) = domain_of(&result.url) {
            groups.entry(domain).or_default().push(result.clone());
        }
    }
    groups
}

fn search_view(conn: &Connection, id: i64) -> Result<SearchView, String> {
    let (criteria, query, retrieved_at, results): (String, String, String, String) = conn
        .query_row(
            "SELECT criteria,query,retrieved_at,results FROM lead_searches WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("这次搜索记录已被清理，请重新搜索。")?;
    let criteria: Criteria =
        serde_json::from_str(&criteria).map_err(|_| "搜索记录已损坏。".to_string())?;
    let stored: StoredResults =
        serde_json::from_str(&results).map_err(|_| "搜索记录已损坏。".to_string())?;
    let people = customers(conn)?;
    // Keep the search engine's order: groups appear where their first result appeared.
    let mut order: Vec<String> = Vec::new();
    for result in &stored.results {
        if let Some(domain) = domain_of(&result.url) {
            if !order.contains(&domain) {
                order.push(domain);
            }
        }
    }
    let mut map = grouped(&stored.results);
    let groups = order
        .into_iter()
        .map(|domain| {
            let rows = map.remove(&domain).unwrap_or_default();
            let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
            Ok(ResultGroup {
                customer_matches: matches(&people, &domain, &titles),
                pool: pool_state(conn, &domain)?,
                directory: DIRECTORIES.contains(&domain.as_str()),
                results: rows
                    .into_iter()
                    .map(|r| SearchResult {
                        title: r.title,
                        url: r.url,
                        description: r.description,
                    })
                    .collect(),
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
        omitted_results: stored.omitted_results,
    })
}

/// Stores a finished search as a snapshot and returns it with duplicate checks.
pub fn record_search(
    dir: PathBuf,
    criteria: Criteria,
    query: String,
    report: SearchReport,
) -> Result<SearchView, String> {
    let stored = StoredResults {
        results: report
            .results
            .into_iter()
            .map(|r| StoredResult {
                title: r.title,
                url: r.url,
                description: r.description,
            })
            .collect(),
        omitted_results: report.omitted_results,
    };
    let mut conn = open(dir)?;
    let tx = conn.transaction().map_err(db_error)?;
    tx.execute(
        "INSERT INTO lead_searches(criteria,query,retrieved_at,results) VALUES(?1,?2,?3,?4)",
        params![
            serde_json::to_string(&criteria).map_err(|_| "无法保存搜索记录。")?,
            query,
            report.retrieved_at,
            serde_json::to_string(&stored).map_err(|_| "无法保存搜索记录。")?,
        ],
    )
    .map_err(db_error)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "DELETE FROM lead_searches WHERE id NOT IN
         (SELECT id FROM lead_searches ORDER BY id DESC LIMIT ?1)",
        [KEPT_SEARCHES],
    )
    .map_err(db_error)?;
    let view = search_view(&tx, id)?;
    tx.commit().map_err(db_error)?;
    Ok(view)
}

pub fn list_searches(dir: PathBuf) -> Result<Vec<SearchSummary>, String> {
    let conn = open(dir)?;
    let rows = conn
        .prepare("SELECT id,query,retrieved_at,results FROM lead_searches ORDER BY id DESC")
        .map_err(db_error)?
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|(id, query, retrieved_at, results)| SearchSummary {
            id,
            query,
            retrieved_at,
            domains: serde_json::from_str::<StoredResults>(&results)
                .map(|s| grouped(&s.results).len())
                .unwrap_or(0),
        })
        .collect())
}

pub fn get_search(dir: PathBuf, id: i64) -> Result<SearchView, String> {
    search_view(&open(dir)?, id)
}

/// Saves or ignores one domain from a search. Evidence accumulates; status is the user's.
pub fn mark_candidate(
    dir: PathBuf,
    search_id: i64,
    domain: String,
    status: CandidateStatus,
) -> Result<Candidate, String> {
    let mut conn = open(dir)?;
    let tx = conn.transaction().map_err(db_error)?;
    let view = search_view(&tx, search_id)?;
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
    let fresh: Vec<Evidence> = group
        .results
        .iter()
        .map(|r| Evidence {
            title: r.title.clone(),
            url: r.url.clone(),
            description: r.description.clone(),
            retrieved_at: view.retrieved_at.clone(),
            query: view.query.clone(),
            manual: false,
        })
        .collect();
    let existing: Option<(i64, String)> = tx
        .query_row(
            "SELECT id,evidence FROM lead_candidates WHERE domain=?1",
            [&domain],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_error)?;
    let id = match existing {
        Some((id, evidence)) => {
            let mut evidence: Vec<Evidence> = serde_json::from_str(&evidence)
                .map_err(|_| "线索的来源记录已损坏，未做修改。".to_string())?;
            for item in fresh {
                if !evidence.iter().any(|e| !e.manual && e.url == item.url) {
                    evidence.push(item);
                }
            }
            // Keep the newest 50 search sources; what the user added by hand stays.
            let found = evidence.iter().filter(|e| !e.manual).count();
            let mut excess = found.saturating_sub(50);
            evidence.retain(|e| {
                let drop = !e.manual && excess > 0;
                excess -= usize::from(drop);
                !drop
            });
            tx.execute(
                "UPDATE lead_candidates SET status=?1,evidence=?2,
                 updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?3",
                params![
                    status.as_str(),
                    serde_json::to_string(&evidence).map_err(|_| "无法保存线索。")?,
                    id
                ],
            )
            .map_err(db_error)?;
            id
        }
        None => {
            let count: i64 = tx
                .query_row("SELECT count(*) FROM lead_candidates", [], |r| r.get(0))
                .map_err(db_error)?;
            if count >= MAX_CANDIDATES {
                return Err("线索池已达 2000 个上限，请先整理不需要的线索。".into());
            }
            let name: String = group.results[0].title.chars().take(120).collect();
            tx.execute(
                "INSERT INTO lead_candidates(domain,name,status,evidence) VALUES(?1,?2,?3,?4)",
                params![
                    domain,
                    name,
                    status.as_str(),
                    serde_json::to_string(&fresh).map_err(|_| "无法保存线索。")?
                ],
            )
            .map_err(db_error)?;
            tx.last_insert_rowid()
        }
    };
    let candidate = read_candidate(&tx, id)?;
    tx.commit().map_err(db_error)?;
    Ok(candidate)
}

pub fn set_candidate_status(
    dir: PathBuf,
    id: i64,
    status: CandidateStatus,
) -> Result<Candidate, String> {
    let conn = open(dir)?;
    let changed = conn
        .execute(
            "UPDATE lead_candidates SET status=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE id=?2",
            params![status.as_str(), id],
        )
        .map_err(db_error)?;
    if changed == 0 {
        return Err("线索不存在，请刷新。".into());
    }
    read_candidate(&conn, id)
}

fn read_candidate(conn: &Connection, id: i64) -> Result<Candidate, String> {
    let people = customers(conn)?;
    let mut candidate = conn.query_row(
        "SELECT id,domain,name,status,evidence,created_at,updated_at FROM lead_candidates WHERE id=?1",
        [id],
        |r| candidate_row(r, &people),
    )
    .optional()
    .map_err(db_error)?
    .ok_or_else(|| "线索不存在，请刷新。".to_string())?;
    candidate.search_profile = evaluation::search_profiles(conn)?.remove(&candidate.domain);
    Ok(candidate)
}

fn candidate_row(r: &rusqlite::Row<'_>, people: &[CustomerRow]) -> rusqlite::Result<Candidate> {
    let domain: String = r.get(1)?;
    let mut all: Vec<Evidence> = serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default();
    all.reverse();
    let (manual_sources, mut evidence): (Vec<_>, Vec<_>) = all.into_iter().partition(|e| e.manual);
    let titles: Vec<&str> = evidence.iter().map(|e| e.title.as_str()).collect();
    let customer_matches = matches(people, &domain, &titles);
    let evidence_count = evidence.len();
    evidence.truncate(LISTED_EVIDENCE);
    Ok(Candidate {
        id: r.get(0)?,
        customer_matches,
        search_profile: None,
        evidence_count,
        manual_sources,
        domain,
        name: r.get(2)?,
        status: CandidateStatus::parse(&r.get::<_, String>(3)?),
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        evidence,
    })
}

pub fn list_candidates(dir: PathBuf) -> Result<Vec<Candidate>, String> {
    let conn = open(dir)?;
    let people = customers(&conn)?;
    let mut statement = conn
        .prepare(
            "SELECT id,domain,name,status,evidence,created_at,updated_at FROM lead_candidates
             ORDER BY updated_at DESC,id DESC",
        )
        .map_err(db_error)?;
    let mut profiles = evaluation::search_profiles(&conn)?;
    let mut rows = statement
        .query_map([], |r| candidate_row(r, &people))
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    for candidate in &mut rows {
        candidate.search_profile = profiles.remove(&candidate.domain);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests;
