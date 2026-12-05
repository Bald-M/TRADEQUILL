//! Lead evaluation (#22): explainable, rule-based fit grading, human review and
//! explicit conversion to a customer.
//!
//! Scores are recomputable from the stored rules and evidence. Missing evidence is shown
//! as unknown, never as a mismatch, and nothing here is a credit or deal-probability score.

use super::{
    customers, db_error, matches, open, read_candidate, registrable, BuyerType, Candidate,
    Criteria, CustomerMatch, Evidence, COUNTRIES, DIRECTORIES,
};
use crate::storage::CustomerInput;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

pub const RULE_VERSION: &str = "lead-rules-v1";
/// Placeholder for the required customer name when no real contact is known.
pub const UNKNOWN_CONTACT: &str = "联系人未知";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Dimension {
    Product,
    Market,
    BuyerType,
    Verifiable,
}

impl Dimension {
    fn weight(self) -> u32 {
        match self {
            Self::Product => 40,
            Self::Market => 25,
            Self::BuyerType => 25,
            Self::Verifiable => 10,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Product => "产品/用途匹配",
            Self::Market => "目标市场",
            Self::BuyerType => "买家类型",
            Self::Verifiable => "可核验业务线索",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FindingStatus {
    Matched,
    Unknown,
    Conflict,
    /// The profile sets no condition for this dimension.
    NotApplicable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Citation {
    pub evidence_index: usize,
    pub title: String,
    pub url: String,
    pub retrieved_at: String,
    pub excerpt: String,
    /// The source was added by the user, not found by a search.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub dimension: Dimension,
    pub label: String,
    pub weight: u32,
    pub status: FindingStatus,
    pub explanation: String,
    pub citations: Vec<Citation>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Grade {
    A,
    B,
    C,
    /// Too little evidence to grade; this is not a negative judgement.
    NeedsVerification,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Assessment {
    pub rule_version: String,
    pub findings: Vec<Finding>,
    /// Weight of matched dimensions over applicable weight, 0–100.
    pub match_score: u32,
    /// Weight of dimensions with any evidence (matched or conflicting), 0–100.
    pub evidence_score: u32,
    pub grade: Grade,
    pub conflicts: Vec<String>,
    pub next_steps: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSet {
    pub version: &'static str,
    pub weights: Vec<(Dimension, &'static str, u32)>,
    pub thresholds: Vec<&'static str>,
    pub missing: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Priority {
    High,
    Normal,
    Low,
}

impl Priority {
    fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Normal => "normal",
            Self::Low => "low",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "high" => Self::High,
            "low" => Self::Low,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub priority: Priority,
    pub reason: String,
    pub note: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewInput {
    pub priority: Priority,
    pub reason: String,
    pub note: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum LinkMode {
    Created,
    Linked,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomerLink {
    pub customer_id: i64,
    pub customer_name: String,
    pub mode: LinkMode,
    pub linked_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredEvaluation {
    pub profile: Criteria,
    pub assessment: Assessment,
    pub evaluated_at: String,
    /// Evidence or rules changed since this evaluation.
    pub stale: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadReview {
    pub candidate_id: i64,
    pub evaluation: Option<StoredEvaluation>,
    /// A saved row exists but its payload cannot be read; this is not "never evaluated".
    pub evaluation_error: Option<String>,
    pub review: Option<Review>,
    /// A model-drafted verification brief the user adopted; kept apart from the
    /// human note and never part of the rule score.
    pub brief: Option<SavedBrief>,
    pub link: Option<CustomerLink>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedBrief {
    pub body: String,
    pub generation: crate::ai::generation::Metadata,
    /// The evaluation the brief was generated from.
    pub evaluated_at: String,
    /// The text differs from the adopted preview.
    pub edited: bool,
    /// The lead was re-evaluated, or its evidence or rules changed, since generation.
    pub outdated: bool,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefInput {
    pub body: String,
    pub generation: crate::ai::generation::Metadata,
    pub evaluated_at: String,
    /// The digest of a newly adopted preview; `None` keeps the stored one when the
    /// user saves edits to the brief already on record.
    pub adopted_digest: Option<String>,
}

const MAX_BRIEF_BODY: usize = 3000;

pub fn brief_digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversionPreview {
    pub candidate: Candidate,
    pub draft: CustomerInput,
    pub duplicates: Vec<CustomerMatch>,
    pub link: Option<CustomerLink>,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ConvertInput {
    Create { customer: CustomerInput },
    Link { customer_id: i64 },
}

pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE lead_evaluations (
            candidate_id INTEGER PRIMARY KEY REFERENCES lead_candidates(id) ON DELETE CASCADE,
            profile TEXT NOT NULL,
            evidence_hash TEXT NOT NULL,
            rule_version TEXT NOT NULL,
            result TEXT NOT NULL,
            evaluated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         );
         CREATE TABLE lead_reviews (
            candidate_id INTEGER PRIMARY KEY REFERENCES lead_candidates(id) ON DELETE CASCADE,
            priority TEXT NOT NULL CHECK (priority IN ('high','normal','low')),
            reason TEXT NOT NULL,
            note TEXT NOT NULL,
            updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         );
         CREATE TABLE lead_customer_links (
            candidate_id INTEGER PRIMARY KEY REFERENCES lead_candidates(id) ON DELETE RESTRICT,
            customer_id INTEGER NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
            mode TEXT NOT NULL CHECK (mode IN ('created','linked')),
            linked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         );",
    )
}

/// schema 10: adopted model briefs, stored apart from the human review.
pub(crate) fn migrate_briefs(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE lead_briefs (
            candidate_id INTEGER PRIMARY KEY REFERENCES lead_candidates(id) ON DELETE CASCADE,
            body TEXT NOT NULL,
            generation TEXT NOT NULL,
            evaluated_at TEXT NOT NULL,
            adopted_digest TEXT NOT NULL,
            updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         );",
    )
}

pub fn rules() -> RuleSet {
    RuleSet {
        version: RULE_VERSION,
        weights: [
            Dimension::Product,
            Dimension::Market,
            Dimension::BuyerType,
            Dimension::Verifiable,
        ]
        .into_iter()
        .map(|d| (d, d.label(), d.weight()))
        .collect(),
        thresholds: vec![
            "证据充分度 < 50：待核实（不评级）",
            "矛盾不计入匹配度，单独列出待核实",
            "匹配度 ≥ 75：A",
            "匹配度 ≥ 50：B",
            "其余：C",
        ],
        missing: "画像未设定的维度不计入；查不到证据记为未知，不扣分，只降低证据充分度。分数按权重比例四舍五入到整数。",
    }
}

const BUYER_WORDS: [(BuyerType, &[&str]); 5] = [
    (
        BuyerType::Importer,
        &["importer", "import", "importing", "importeur"],
    ),
    (
        BuyerType::Distributor,
        &["distributor", "distribution", "distributing", "vertrieb"],
    ),
    (
        BuyerType::Wholesaler,
        &["wholesaler", "wholesale", "großhandel", "grosshandel"],
    ),
    (
        BuyerType::Retailer,
        // "shop"/"store" appear on most brand pages ("shop now"), so they are not used.
        &["retailer", "retail", "retailers"],
    ),
    (
        BuyerType::Manufacturer,
        &["manufacturer", "manufacturing", "factory", "hersteller"],
    ),
];

const STOP_WORDS: [&str; 8] = ["and", "for", "the", "with", "of", "pro", "new", "set"];

/// What the source itself says. The name of a manual source is the user's own label.
fn source_words(evidence: &Evidence) -> String {
    if evidence.manual {
        evidence.description.clone()
    } else {
        format!("{} {}", evidence.title, evidence.description)
    }
}

fn text_of(evidence: &Evidence) -> String {
    format!(" {} ", source_words(evidence)).to_lowercase()
}

/// Singular form for matching: "bottles" and "bottle" compare equal.
fn stem(word: &str) -> &str {
    if word.chars().count() > 3 {
        word.strip_suffix('s').unwrap_or(word)
    } else {
        word
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2 && !STOP_WORDS.contains(w))
        .map(|w| stem(w).to_string())
        .collect()
}

fn contains_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric())
        .any(|w| stem(w) == stem(word))
}

/// Whole-word phrase match: "india" does not match "indiana".
fn contains_phrase(text: &str, phrase: &str) -> bool {
    let tokens = |t: &str| -> Vec<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let (text, phrase) = (tokens(text), tokens(phrase));
    !phrase.is_empty() && text.windows(phrase.len()).any(|w| w == phrase.as_slice())
}

fn cite(index: usize, evidence: &Evidence, needle: &str) -> Citation {
    let haystack = source_words(evidence);
    let lower = haystack.to_lowercase();
    // Byte offsets only line up when lowercasing kept every character's length.
    let found = (lower.len() == haystack.len())
        .then(|| lower.find(needle))
        .flatten();
    let excerpt = match found {
        Some(at) => {
            let start = lower[..at]
                .char_indices()
                .rev()
                .nth(40)
                .map_or(0, |(i, _)| i);
            haystack
                .get(start..)
                .unwrap_or(&haystack)
                .chars()
                .take(160)
                .collect()
        }
        None => haystack.chars().take(160).collect(),
    };
    Citation {
        evidence_index: index,
        title: evidence.title.clone(),
        url: evidence.url.clone(),
        retrieved_at: evidence.retrieved_at.clone(),
        excerpt,
        manual: evidence.manual,
    }
}

fn origin(evidence: &Evidence) -> &'static str {
    if evidence.manual {
        "人工补充来源"
    } else {
        "搜索摘要"
    }
}

/// ccTLD for a country code; GB sites use `.uk`.
fn country_tld(code: &str) -> String {
    if code == "GB" {
        "uk".into()
    } else {
        code.to_lowercase()
    }
}

fn finding(
    dimension: Dimension,
    status: FindingStatus,
    explanation: String,
    citations: Vec<Citation>,
) -> Finding {
    Finding {
        dimension,
        label: dimension.label().into(),
        weight: dimension.weight(),
        status,
        explanation,
        citations,
    }
}

/// Pure, recomputable rule evaluation of one candidate's evidence against a profile.
pub fn assess(profile: &Criteria, domain: &str, evidence: &[Evidence]) -> Assessment {
    let texts: Vec<String> = evidence.iter().map(text_of).collect();
    let checked = if evidence.iter().any(|e| e.manual) {
        "现有摘要和人工补充来源"
    } else {
        "现有摘要"
    };
    let mut findings = Vec::new();

    // Product: most profile terms appear in one evidence item.
    let terms = words(&profile.product);
    let needed = terms.len().clamp(1, 2);
    let product_hit = texts.iter().enumerate().find_map(|(i, text)| {
        let hits: Vec<&String> = terms.iter().filter(|t| contains_word(text, t)).collect();
        (hits.len() >= needed).then(|| (i, hits.into_iter().cloned().collect::<Vec<_>>()))
    });
    findings.push(match (terms.is_empty(), product_hit) {
        (true, _) => finding(
            Dimension::Product,
            FindingStatus::Unknown,
            "画像中的产品没有可比对的词。".into(),
            vec![],
        ),
        (false, Some((i, hits))) => finding(
            Dimension::Product,
            FindingStatus::Matched,
            format!("{}提到 {}。", origin(&evidence[i]), hits.join("、")),
            vec![cite(i, &evidence[i], &hits[0])],
        ),
        (false, None) => finding(
            Dimension::Product,
            FindingStatus::Unknown,
            format!("{checked}未提到 {}。", terms.join("、")),
            vec![],
        ),
    });

    // Market: the site's country domain or a mention of the country.
    findings.push(if profile.country.is_empty() {
        finding(
            Dimension::Market,
            FindingStatus::NotApplicable,
            "画像未限定国家。".into(),
            vec![],
        )
    } else {
        let name = COUNTRIES
            .iter()
            .find(|(c, _)| *c == profile.country)
            .map_or(profile.country.as_str(), |(_, n)| *n);
        let tld = domain.rsplit('.').next().unwrap_or("");
        let other_country = COUNTRIES
            .iter()
            .find(|(c, _)| *c != profile.country && country_tld(c) == tld)
            .map(|(_, n)| *n);
        let mention = texts.iter().position(|t| contains_phrase(t, name));
        // The domain itself is the evidence for domain-based conclusions.
        let site = |explanation: String, status| {
            let citations = evidence
                .iter()
                .enumerate()
                .find(|(_, e)| !e.manual)
                .map(|(i, e)| Citation {
                    evidence_index: i,
                    title: e.title.clone(),
                    url: e.url.clone(),
                    retrieved_at: e.retrieved_at.clone(),
                    excerpt: format!("网站域名：{domain}"),
                    manual: false,
                })
                .into_iter()
                .collect();
            finding(Dimension::Market, status, explanation, citations)
        };
        match (tld == country_tld(&profile.country), mention, other_country) {
            (true, _, _) => site(
                format!("网站使用 .{tld} 国家域名。"),
                FindingStatus::Matched,
            ),
            (false, Some(i), _) => finding(
                Dimension::Market,
                FindingStatus::Matched,
                format!("{}提到 {name}。", origin(&evidence[i])),
                vec![cite(i, &evidence[i], &name.to_lowercase())],
            ),
            (false, None, Some(other)) => site(
                format!(
                    "网站使用 .{tld}（{other}）域名，{checked}未提到目标国家 {name}；可能只是所在国不同，请核实是否经营 {name} 市场。"
                ),
                FindingStatus::Conflict,
            ),
            (false, None, None) => finding(
                Dimension::Market,
                FindingStatus::Unknown,
                format!("{checked}无法确认是否在 {name} 经营。"),
                vec![],
            ),
        }
    });

    // Buyer type: role words in the summaries.
    findings.push(
        match BUYER_WORDS.iter().find(|(t, _)| *t == profile.buyer_type) {
            None => finding(
                Dimension::BuyerType,
                FindingStatus::NotApplicable,
                "画像未限定买家类型。".into(),
                vec![],
            ),
            Some((_, synonyms)) => {
                let hit = texts.iter().enumerate().find_map(|(i, text)| {
                    synonyms
                        .iter()
                        .find(|w| contains_word(text, w))
                        .map(|w| (i, *w))
                });
                match hit {
                    Some((i, word)) => finding(
                        Dimension::BuyerType,
                        FindingStatus::Matched,
                        format!("{}出现「{word}」。", origin(&evidence[i])),
                        vec![cite(i, &evidence[i], word)],
                    ),
                    None => finding(
                        Dimension::BuyerType,
                        FindingStatus::Unknown,
                        format!("{checked}无法确认买家类型。"),
                        vec![],
                    ),
                }
            }
        },
    );

    // Verifiable: an own company site with a described page; only a search finds that.
    let described = evidence
        .iter()
        .position(|e| !e.manual && !e.description.trim().is_empty());
    findings.push(match (DIRECTORIES.contains(&domain), described) {
        (false, Some(i)) => finding(
            Dimension::Verifiable,
            FindingStatus::Matched,
            format!(
                "有企业网站 {domain}，共 {} 条搜索来源。",
                evidence.iter().filter(|e| !e.manual).count()
            ),
            vec![cite(i, &evidence[i], "")],
        ),
        _ => finding(
            Dimension::Verifiable,
            FindingStatus::Unknown,
            "缺少可核验的企业网站描述。".into(),
            vec![],
        ),
    });

    let applicable: u32 = findings
        .iter()
        .filter(|f| f.status != FindingStatus::NotApplicable)
        .map(|f| f.weight)
        .sum();
    let sum = |pred: &dyn Fn(FindingStatus) -> bool| -> u32 {
        findings
            .iter()
            .filter(|f| pred(f.status))
            .map(|f| f.weight)
            .sum()
    };
    let percent = |part: u32| {
        (part * 100 + applicable / 2)
            .checked_div(applicable)
            .unwrap_or(0)
    };
    let match_score = percent(sum(&|s| s == FindingStatus::Matched));
    let evidence_score = percent(sum(&|s| {
        matches!(s, FindingStatus::Matched | FindingStatus::Conflict)
    }));
    let conflicts: Vec<String> = findings
        .iter()
        .filter(|f| f.status == FindingStatus::Conflict)
        .map(|f| format!("{}：{}", f.label, f.explanation))
        .collect();
    let grade = if evidence_score < 50 {
        Grade::NeedsVerification
    } else if match_score >= 75 {
        Grade::A
    } else if match_score >= 50 {
        Grade::B
    } else {
        Grade::C
    };
    let next_steps = findings
        .iter()
        .filter(|f| matches!(f.status, FindingStatus::Unknown | FindingStatus::Conflict))
        .map(|f| match f.dimension {
            Dimension::Product => format!("查看官网产品页，核实是否经营「{}」。", profile.product),
            Dimension::Market => "核实企业所在国家和主要销售市场。".into(),
            Dimension::BuyerType => "核实企业是进口、分销、批发、零售还是生产。".into(),
            Dimension::Verifiable => "寻找企业自己的官网或公开注册信息。".into(),
        })
        .collect();
    Assessment {
        rule_version: RULE_VERSION.into(),
        findings,
        match_score,
        evidence_score,
        grade,
        conflicts,
        next_steps,
    }
}

fn all_evidence(conn: &Connection, candidate_id: i64) -> Result<(String, Vec<Evidence>), String> {
    let (domain, raw): (String, String) = conn
        .query_row(
            "SELECT domain,evidence FROM lead_candidates WHERE id=?1",
            [candidate_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("线索不存在，请刷新。")?;
    let evidence = serde_json::from_str(&raw).map_err(|_| "线索的来源记录已损坏。".to_string())?;
    Ok((domain, evidence))
}

/// Evaluation and conversion apply to saved leads; ignored ones must be restored first.
fn require_saved(conn: &Connection, candidate_id: i64) -> Result<(), String> {
    let status: String = conn
        .query_row(
            "SELECT status FROM lead_candidates WHERE id=?1",
            [candidate_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("线索不存在，请刷新。")?;
    if status != "saved" {
        return Err("这条线索已忽略，请先恢复到已保存。".into());
    }
    Ok(())
}

fn evidence_hash(evidence: &[Evidence]) -> String {
    let json = serde_json::to_string(evidence).unwrap_or_default();
    format!("{:x}", Sha256::digest(json.as_bytes()))
}

/// The conditions of the newest stored search that found this site, if still kept.
pub fn default_profile(dir: PathBuf, candidate_id: i64) -> Result<Option<Criteria>, String> {
    let conn = open(dir)?;
    let (domain, _) = all_evidence(&conn, candidate_id)?;
    Ok(search_profiles(&conn)?.remove(&domain))
}

/// Read the bounded search history once for a whole candidate list. Newer searches win;
/// a missing or invalid snapshot leaves the target unknown rather than inferring it.
pub(super) fn search_profiles(
    conn: &Connection,
) -> Result<std::collections::HashMap<String, Criteria>, String> {
    let mut profiles = std::collections::HashMap::new();
    let mut statement = conn
        .prepare("SELECT criteria,results FROM lead_searches ORDER BY id DESC")
        .map_err(db_error)?;
    let rows = statement
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(db_error)?;
    for row in rows {
        let (criteria, results) = row.map_err(db_error)?;
        let criteria = serde_json::from_str::<Criteria>(&criteria)
            .ok()
            .and_then(|criteria| super::normalize_criteria(criteria).ok());
        let urls: Vec<String> = serde_json::from_str::<serde_json::Value>(&results)
            .ok()
            .and_then(|v| v.get("results").cloned())
            .and_then(|v| serde_json::from_value::<Vec<serde_json::Value>>(v).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| r.get("url").and_then(|u| u.as_str()).map(str::to_string))
            .collect();
        for url in urls {
            if let Some(domain) = url::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(registrable))
            {
                profiles.entry(domain).or_insert_with(|| criteria.clone());
            }
        }
    }
    Ok(profiles
        .into_iter()
        .filter_map(|(domain, profile)| profile.map(|profile| (domain, profile)))
        .collect())
}

pub fn evaluate(dir: PathBuf, candidate_id: i64, profile: Criteria) -> Result<LeadReview, String> {
    let profile = super::normalize_criteria(profile)?;
    let mut conn = open(dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    require_saved(&tx, candidate_id)?;
    let (domain, evidence) = all_evidence(&tx, candidate_id)?;
    let assessment = assess(&profile, &domain, &evidence);
    tx.execute(
        "INSERT INTO lead_evaluations(candidate_id,profile,evidence_hash,rule_version,result)
         VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(candidate_id) DO UPDATE SET profile=excluded.profile,
           evidence_hash=excluded.evidence_hash, rule_version=excluded.rule_version,
           result=excluded.result, evaluated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![
            candidate_id,
            serde_json::to_string(&profile).map_err(|_| "无法保存评估。")?,
            evidence_hash(&evidence),
            RULE_VERSION,
            serde_json::to_string(&assessment).map_err(|_| "无法保存评估。")?,
        ],
    )
    .map_err(db_error)?;
    let view = review_view(&tx, candidate_id)?;
    tx.commit().map_err(db_error)?;
    Ok(view)
}

fn review_view(conn: &Connection, candidate_id: i64) -> Result<LeadReview, String> {
    let (_, evidence) = all_evidence(conn, candidate_id)?;
    let saved_evaluation = conn
        .query_row(
            "SELECT profile,evidence_hash,rule_version,result,evaluated_at FROM lead_evaluations
             WHERE candidate_id=?1",
            [candidate_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?;
    let had_evaluation = saved_evaluation.is_some();
    let evaluation = saved_evaluation.and_then(|(profile, hash, version, result, evaluated_at)| {
        Some(StoredEvaluation {
            profile: super::normalize_criteria(serde_json::from_str(&profile).ok()?).ok()?,
            assessment: serde_json::from_str(&result).ok()?,
            stale: hash != evidence_hash(&evidence) || version != RULE_VERSION,
            evaluated_at,
        })
    });
    let evaluation_error = (had_evaluation && evaluation.is_none()).then(|| {
        "已有评估记录无法读取；原记录与人工复核已保留，请重新确认目标画像后评估。".to_string()
    });
    let review = conn
        .query_row(
            "SELECT priority,reason,note,updated_at FROM lead_reviews WHERE candidate_id=?1",
            [candidate_id],
            |r| {
                Ok(Review {
                    priority: Priority::parse(&r.get::<_, String>(0)?),
                    reason: r.get(1)?,
                    note: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            },
        )
        .optional()
        .map_err(db_error)?;
    let current = evaluation
        .as_ref()
        .filter(|e| !e.stale)
        .map(|e| e.evaluated_at.clone());
    let brief = conn
        .query_row(
            "SELECT body,generation,evaluated_at,adopted_digest,updated_at FROM lead_briefs
             WHERE candidate_id=?1",
            [candidate_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?
        // Like evaluations, an unreadable record shows as absent instead of failing.
        .and_then(|(body, generation, evaluated_at, digest, updated_at)| {
            Some(SavedBrief {
                generation: serde_json::from_str(&generation).ok()?,
                edited: brief_digest(&body) != digest,
                outdated: current.as_deref() != Some(evaluated_at.as_str()),
                body,
                evaluated_at,
                updated_at,
            })
        });
    Ok(LeadReview {
        candidate_id,
        evaluation,
        evaluation_error,
        review,
        brief,
        link: link_of(conn, candidate_id)?,
    })
}

fn link_of(conn: &Connection, candidate_id: i64) -> Result<Option<CustomerLink>, String> {
    conn.query_row(
        "SELECT l.customer_id,c.name,c.company,l.mode,l.linked_at FROM lead_customer_links l
         JOIN customers c ON c.id=l.customer_id WHERE l.candidate_id=?1",
        [candidate_id],
        |r| {
            let name: String = r.get(1)?;
            let company: String = r.get(2)?;
            Ok(CustomerLink {
                customer_id: r.get(0)?,
                customer_name: if company.is_empty() {
                    name
                } else {
                    format!("{company}（{name}）")
                },
                mode: if r.get::<_, String>(3)? == "created" {
                    LinkMode::Created
                } else {
                    LinkMode::Linked
                },
                linked_at: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(db_error)
}

pub fn list_reviews(dir: PathBuf) -> Result<Vec<LeadReview>, String> {
    let conn = open(dir)?;
    let ids = conn
        .prepare(
            "SELECT id FROM lead_candidates WHERE id IN
               (SELECT candidate_id FROM lead_evaluations UNION SELECT candidate_id FROM lead_reviews
                UNION SELECT candidate_id FROM lead_customer_links
                UNION SELECT candidate_id FROM lead_briefs)",
        )
        .map_err(db_error)?
        .query_map([], |r| r.get::<_, i64>(0))
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    ids.into_iter().map(|id| review_view(&conn, id)).collect()
}

/// What a model brief may read: the lead's own saved search snippets, the profile it
/// was evaluated against and the rule findings. Scores, the grade, human priority,
/// notes and customer records are not included.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefContext {
    pub lead: String,
    /// All snippets kept for the lead; at most `MAX_BRIEF_SOURCES` newest are sent.
    pub total_sources: usize,
    pub domain: String,
    pub product: String,
    pub country: String,
    pub buyer_type: super::BuyerType,
    pub findings: Vec<BriefFinding>,
    pub sources: Vec<BriefSource>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefFinding {
    pub dimension: Dimension,
    pub label: String,
    pub status: FindingStatus,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefSource {
    pub id: usize,
    pub title: String,
    pub url: String,
    pub description: String,
    pub retrieved_at: String,
}

const MAX_BRIEF_SOURCES: usize = 40;
const MAX_BRIEF_CONTEXT_BYTES: usize = 48 * 1024;

pub fn dimension_label(dimension: Dimension) -> &'static str {
    dimension.label()
}

/// Search snippets as plain text: markup such as Brave's `<strong>` around matched
/// words is removed and common entities decoded, so a quote can match what is read.
pub fn plain_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        // Only "<b", "</b" and the like open a tag; "MOQ <100" stays text.
        let opens = c == '<'
            && chars
                .get(i + 1)
                .is_some_and(|n| n.is_ascii_alphabetic() || *n == '/');
        match c {
            '<' if opens && !in_tag => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let decoded = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Reads the current, non-stale evaluation the user is looking at.
pub fn prepare_brief(
    dir: PathBuf,
    candidate_id: i64,
    expected_evaluated_at: &str,
) -> Result<BriefContext, String> {
    let conn = open(dir)?;
    require_saved(&conn, candidate_id)?;
    let view = review_view(&conn, candidate_id)?;
    let evaluation = view
        .evaluation
        .ok_or("这条线索还没有评估，请先按规则评估。")?;
    if evaluation.stale || evaluation.evaluated_at != expected_evaluated_at {
        return Err("线索的证据或评估已变化，请重新评估后再生成核实要点。".into());
    }
    let (domain, mut evidence) = all_evidence(&conn, candidate_id)?;
    // What the user added by hand is never sent to a model.
    evidence.retain(|e| !e.manual);
    let lead: String = conn
        .query_row(
            "SELECT name FROM lead_candidates WHERE id=?1",
            [candidate_id],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let context = BriefContext {
        lead: plain_text(&lead),
        domain,
        product: evaluation.profile.product,
        country: evaluation.profile.country,
        buyer_type: evaluation.profile.buyer_type,
        findings: evaluation
            .assessment
            .findings
            .iter()
            .map(|f| BriefFinding {
                dimension: f.dimension,
                label: f.label.clone(),
                status: f.status,
            })
            .collect(),
        total_sources: evidence.len(),
        // Newest first, so a long history drops its oldest snippets.
        sources: evidence
            .iter()
            .rev()
            .take(MAX_BRIEF_SOURCES)
            .enumerate()
            .map(|(i, e)| BriefSource {
                id: i + 1,
                title: plain_text(&e.title),
                url: e.url.clone(),
                description: plain_text(&e.description),
                retrieved_at: e.retrieved_at.clone(),
            })
            .collect(),
    };
    let size = serde_json::to_vec(&context).map_or(usize::MAX, |v| v.len());
    if size > MAX_BRIEF_CONTEXT_BYTES {
        return Err("这条线索的来源内容超过 48 KiB，无法发送给模型。".into());
    }
    Ok(context)
}

/// Stores the brief the user adopted and possibly edited; replaces any earlier one.
pub fn save_brief(
    dir: PathBuf,
    candidate_id: i64,
    input: BriefInput,
) -> Result<LeadReview, String> {
    let body = input.body.trim().replace("\r\n", "\n");
    if body.is_empty() {
        return Err("核实要点为空；不需要时请清除。".into());
    }
    if body.chars().count() > MAX_BRIEF_BODY {
        return Err(format!("核实要点不能超过 {MAX_BRIEF_BODY} 字符。"));
    }
    input.generation.validate()?;
    if chrono::DateTime::parse_from_rfc3339(&input.evaluated_at).is_err() {
        return Err("核实要点的评估时间无效。".into());
    }
    let conn = open(dir)?;
    require_saved(&conn, candidate_id)?;
    let adopted_digest = match input.adopted_digest {
        Some(digest) => digest,
        None => conn
            .query_row(
                "SELECT adopted_digest FROM lead_briefs WHERE candidate_id=?1",
                [candidate_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or("没有已保存的核实要点可供修改，请重新生成。")?,
    };
    if adopted_digest.len() != 64 || !adopted_digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("核实要点记录无效，请重新生成。".into());
    }
    conn.execute(
        "INSERT INTO lead_briefs(candidate_id,body,generation,evaluated_at,adopted_digest)
         VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(candidate_id) DO UPDATE SET body=excluded.body,
           generation=excluded.generation, evaluated_at=excluded.evaluated_at,
           adopted_digest=excluded.adopted_digest,
           updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![
            candidate_id,
            body,
            serde_json::to_string(&input.generation).map_err(|_| "无法保存核实要点。")?,
            input.evaluated_at,
            adopted_digest.to_ascii_lowercase(),
        ],
    )
    .map_err(db_error)?;
    review_view(&conn, candidate_id)
}

pub fn clear_brief(dir: PathBuf, candidate_id: i64) -> Result<LeadReview, String> {
    let conn = open(dir)?;
    all_evidence(&conn, candidate_id)?;
    conn.execute(
        "DELETE FROM lead_briefs WHERE candidate_id=?1",
        [candidate_id],
    )
    .map_err(db_error)?;
    review_view(&conn, candidate_id)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualSourceInput {
    pub title: String,
    /// Optional; a business card or a call has no link.
    pub url: String,
    pub excerpt: String,
    pub observed_on: String,
}

/// The lead and its review after its sources changed.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceChange {
    pub candidate: Candidate,
    pub review: LeadReview,
}

const MAX_MANUAL_SOURCES: usize = 20;

fn store_evidence(
    tx: &Transaction<'_>,
    candidate_id: i64,
    evidence: &[Evidence],
) -> Result<SourceChange, String> {
    tx.execute(
        "UPDATE lead_candidates SET evidence=?1,
         updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2",
        params![
            serde_json::to_string(evidence).map_err(|_| "无法保存线索来源。")?,
            candidate_id
        ],
    )
    .map_err(db_error)?;
    Ok(SourceChange {
        candidate: read_candidate(tx, candidate_id)?,
        review: review_view(tx, candidate_id)?,
    })
}

/// Adds a source the user found themselves. The platform does not open the link.
pub fn add_source(
    dir: PathBuf,
    candidate_id: i64,
    input: ManualSourceInput,
) -> Result<SourceChange, String> {
    let title = super::clean(&input.title, "来源名称", 200, true)?;
    let url = super::clean(&input.url, "来源网址", 2048, false)?;
    if !url.is_empty()
        && !url::Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
    {
        return Err("来源网址无效，请填写 http(s) 开头的完整地址，或留空。".into());
    }
    let excerpt = input.excerpt.trim().replace("\r\n", "\n");
    if excerpt.is_empty() || excerpt.chars().count() > 1000 {
        return Err("摘录不能为空，不能超过 1000 字符。".into());
    }
    let date = chrono::NaiveDate::parse_from_str(input.observed_on.trim(), "%Y-%m-%d")
        .map_err(|_| "来源日期格式应为 YYYY-MM-DD。".to_string())?;
    if date > chrono::Local::now().date_naive() {
        return Err("来源日期不能晚于今天。".into());
    }
    let source = Evidence {
        title,
        url,
        description: excerpt,
        retrieved_at: date.format("%Y-%m-%d").to_string(),
        query: String::new(),
        manual: true,
    };
    let mut conn = open(dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    require_saved(&tx, candidate_id)?;
    let (_, mut evidence) = all_evidence(&tx, candidate_id)?;
    if evidence.contains(&source) {
        return Err("这条来源已经补充过。".into());
    }
    if evidence.iter().filter(|e| e.manual).count() >= MAX_MANUAL_SOURCES {
        return Err(format!(
            "每条线索最多补充 {MAX_MANUAL_SOURCES} 条来源，请先删除不需要的。"
        ));
    }
    evidence.push(source);
    let change = store_evidence(&tx, candidate_id, &evidence)?;
    tx.commit().map_err(db_error)?;
    Ok(change)
}

/// Removes one source the user added; search evidence cannot be removed here.
pub fn delete_source(
    dir: PathBuf,
    candidate_id: i64,
    source: Evidence,
) -> Result<SourceChange, String> {
    let mut conn = open(dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    require_saved(&tx, candidate_id)?;
    let (_, mut evidence) = all_evidence(&tx, candidate_id)?;
    let at = evidence
        .iter()
        .position(|e| e.manual && *e == source)
        .ok_or("这条补充来源不存在，请刷新。")?;
    evidence.remove(at);
    let change = store_evidence(&tx, candidate_id, &evidence)?;
    tx.commit().map_err(db_error)?;
    Ok(change)
}

/// Human priority and reason, kept apart from the rule grade and never overwritten by it.
pub fn save_review(
    dir: PathBuf,
    candidate_id: i64,
    input: ReviewInput,
) -> Result<LeadReview, String> {
    let reason = super::clean(
        &input.reason,
        "调整理由",
        300,
        input.priority != Priority::Normal,
    )?;
    let note = input.note.trim().to_string();
    if note.chars().count() > 2000 {
        return Err("人工备注不能超过 2000 字符。".into());
    }
    let conn = open(dir)?;
    all_evidence(&conn, candidate_id)?;
    conn.execute(
        "INSERT INTO lead_reviews(candidate_id,priority,reason,note) VALUES(?1,?2,?3,?4)
         ON CONFLICT(candidate_id) DO UPDATE SET priority=excluded.priority,
           reason=excluded.reason, note=excluded.note,
           updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![candidate_id, input.priority.as_str(), reason, note],
    )
    .map_err(db_error)?;
    review_view(&conn, candidate_id)
}

/// The proposed customer fields and possible duplicates; writes nothing.
pub fn preview_conversion(dir: PathBuf, candidate_id: i64) -> Result<ConversionPreview, String> {
    let conn = open(dir)?;
    let candidate = read_candidate(&conn, candidate_id)?;
    let country = conn
        .query_row(
            "SELECT profile FROM lead_evaluations WHERE candidate_id=?1",
            [candidate_id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_error)?
        .and_then(|p| serde_json::from_str::<Criteria>(&p).ok())
        .and_then(|p| {
            COUNTRIES
                .iter()
                .find(|(c, _)| *c == p.country)
                .map(|(_, n)| (*n).to_string())
        })
        .unwrap_or_default();
    let draft = CustomerInput {
        id: None,
        name: UNKNOWN_CONTACT.into(),
        company: candidate.name.chars().take(160).collect(),
        email: String::new(),
        phone: String::new(),
        country,
        source: "线索智搜".into(),
        notes: format!(
            "网站：{}（来自线索智搜，共 {} 条搜索来源；联系人未知，未读取网站）",
            candidate.domain, candidate.evidence_count
        ),
    };
    let people = customers(&conn)?;
    let titles: Vec<&str> = candidate
        .evidence
        .iter()
        .map(|e| e.title.as_str())
        .collect();
    Ok(ConversionPreview {
        duplicates: matches(&people, &candidate.domain, &titles),
        link: link_of(&conn, candidate_id)?,
        candidate,
        draft,
    })
}

/// Creates or links exactly one customer for a lead, all-or-nothing. Repeating a
/// conversion returns the existing link and never creates a second customer.
pub fn convert(dir: PathBuf, candidate_id: i64, input: ConvertInput) -> Result<LeadReview, String> {
    let mut conn = open(dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    require_saved(&tx, candidate_id)?;
    if let Some(existing) = link_of(&tx, candidate_id)? {
        // A repeated click is fine; a request for a different customer is not silently ignored.
        let same = match &input {
            ConvertInput::Create { .. } => existing.mode == LinkMode::Created,
            ConvertInput::Link { customer_id } => *customer_id == existing.customer_id,
        };
        if !same {
            return Err(format!(
                "该线索已关联客户「{}」，未做任何修改。",
                existing.customer_name
            ));
        }
        return review_view(&tx, candidate_id);
    }
    let (customer_id, mode) = match input {
        ConvertInput::Create { mut customer } => {
            customer.id = None;
            (
                crate::storage::insert_customer(&tx, customer)?,
                LinkMode::Created,
            )
        }
        ConvertInput::Link { customer_id } => {
            let exists: bool = tx
                .query_row("SELECT 1 FROM customers WHERE id=?1", [customer_id], |_| {
                    Ok(true)
                })
                .optional()
                .map_err(db_error)?
                .unwrap_or(false);
            if !exists {
                return Err("要关联的客户不存在，请刷新。".into());
            }
            (customer_id, LinkMode::Linked)
        }
    };
    tx.execute(
        "INSERT INTO lead_customer_links(candidate_id,customer_id,mode) VALUES(?1,?2,?3)",
        params![
            candidate_id,
            customer_id,
            if mode == LinkMode::Created {
                "created"
            } else {
                "linked"
            }
        ],
    )
    .map_err(db_error)?;
    let view = review_view(&tx, candidate_id)?;
    tx.commit().map_err(db_error)?;
    Ok(view)
}

#[cfg(test)]
mod tests;
