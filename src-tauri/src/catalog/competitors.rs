//! Local competitor comparison reports (#25, local stage).
//!
//! The user enters our product facts and competitor material by hand; every known cell
//! carries its own source, excerpt and observation date. The platform, not a model,
//! decides whether prices are comparable and never ranks prices. Nothing here fetches
//! web pages; an optional model summary is built from a saved report (see
//! `ai::generation::competitor`) and only ever adopted into the summary by the user.

pub mod pages;
pub mod search;

use super::{answers::product_fields, db_error, open_catalog, read_product};
use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::PathBuf};

const MAX_REPORTS: i64 = 200;
const MAX_REPORT_BYTES: i64 = 5 * 1024 * 1024;
const MAX_COMPETITORS: usize = 5;
const MAX_DIMENSIONS: usize = 30;
/// Tiers beyond the first one.
const MAX_PRICE_TIERS: usize = 9;
/// Evidence older than this is shown as possibly outdated.
const STALE_AFTER_DAYS: i64 = 180;
/// Prices collected further apart than this are not treated as the same moment.
const PRICE_DATE_SPREAD_DAYS: i64 = 90;
const CURRENCIES: [&str; 6] = ["USD", "CNY", "EUR", "GBP", "JPY", "HKD"];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Own,
    Direct,
    Reference,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Subject {
    pub role: Role,
    pub name: String,
    pub model: String,
    pub company: String,
    /// Shown as text; it is the default address when the user chooses to read a page.
    pub website: String,
    pub product_id: Option<i64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum DimensionKind {
    Text,
    Price,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Dimension {
    pub label: String,
    pub kind: DimensionKind,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CellStatus {
    Known,
    Unknown,
    NotApplicable,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceKind {
    /// Checked by the user against an authoritative source.
    Verified,
    /// The competitor's own marketing claim.
    Marketing,
    /// Material the user supplied (quote sheet, catalogue, notes).
    UserMaterial,
    /// Copied from our own product archive; checked against it on every read.
    ProductArchive,
    /// Quoted from a saved web search result; the website itself was not opened.
    SearchSnippet,
    /// Quoted from a page the user had the app read; what it says is not verified.
    WebPage,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub kind: EvidenceKind,
    pub source: String,
    pub excerpt: String,
    pub observed_on: String,
    /// The saved search this excerpt was quoted from; only for `SearchSnippet`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_id: Option<i64>,
    /// The page snapshot this excerpt was quoted from; only for `WebPage`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<i64>,
}

/// The unit price from a higher quantity on, in the price's own currency and unit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PriceTier {
    pub min_quantity: u64,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Price {
    /// Decimal text, validated but never converted between currencies.
    pub amount: String,
    pub currency: String,
    pub unit: String,
    pub min_quantity: Option<u64>,
    /// Trade, tax and shipping terms, e.g. "FOB Ningbo, excl. VAT".
    pub terms: String,
    /// Further quantity tiers; left out when empty, so older reports keep their form.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tiers: Vec<PriceTier>,
}

impl Price {
    /// Every starting quantity, the first tier included; `None` when that one is unknown.
    fn quantities(&self) -> Option<Vec<u64>> {
        let first = self.min_quantity?;
        Some(
            std::iter::once(first)
                .chain(self.tiers.iter().map(|t| t.min_quantity))
                .collect(),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub subject: usize,
    pub dimension: usize,
    pub status: CellStatus,
    pub value: String,
    pub price: Option<Price>,
    pub evidence: Option<Evidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub title: String,
    pub subjects: Vec<Subject>,
    pub dimensions: Vec<Dimension>,
    pub cells: Vec<Cell>,
    /// Human-written similarities, differences and positioning notes.
    pub summary: String,
    /// Questions still to verify.
    pub open_questions: String,
    /// Set when the summary started from an adopted model preview; later edits keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_generation: Option<crate::ai::generation::Metadata>,
    /// Fingerprint of the title, subjects, dimensions and cells the adopted summary
    /// was generated from; a later change marks the summary as outdated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_basis: Option<String>,
    /// Digest of the adopted preview text; a different summary counts as edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_digest: Option<String>,
}

/// How a summary that started from a model preview relates to the report now.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SummaryState {
    pub edited: bool,
    pub outdated: bool,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CellFlag {
    Ok,
    Stale,
    /// A product-archive fact no longer matches the archive.
    ArchiveChanged,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheck {
    pub dimension: usize,
    pub comparable: bool,
    pub reasons: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportView {
    pub id: i64,
    pub revision: i64,
    pub report: Report,
    pub cell_flags: Vec<CellFlag>,
    pub price_checks: Vec<PriceCheck>,
    pub summary_state: Option<SummaryState>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveInput {
    pub id: Option<i64>,
    pub expected_revision: Option<i64>,
    pub request_key: String,
    pub report: Report,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductFact {
    pub label: String,
    pub value: String,
}

pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE competitor_reports (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        request_key TEXT NOT NULL UNIQUE,
        payload_hash TEXT NOT NULL,
        revision INTEGER NOT NULL DEFAULT 1,
        data TEXT NOT NULL,
        created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
        updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
    );",
    )
}

fn text(value: &str, label: &str, max: usize, required: bool) -> Result<String, String> {
    let value = value.trim().replace("\r\n", "\n");
    if (required && value.is_empty()) || value.chars().count() > max || value.contains('\0') {
        return Err(if required {
            format!("{label}不能为空，且不能超过 {max} 字符。")
        } else {
            format!("{label}不能超过 {max} 字符。")
        });
    }
    Ok(value)
}

fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn subject_label(subject: &Subject) -> String {
    if subject.model.is_empty() {
        subject.name.clone()
    } else {
        format!("{} {}", subject.name, subject.model)
    }
}

/// Our product's whitelisted archive fields, the only facts that may use
/// `EvidenceKind::ProductArchive`. Internal notes, suppliers and costs are never read.
fn archive_facts(conn: &Connection, product_id: i64) -> Result<Vec<ProductFact>, String> {
    let product = read_product(conn, product_id)?;
    Ok(product_fields(&product)
        .into_iter()
        .map(|(_, label, value)| ProductFact { label, value })
        .collect())
}

pub fn product_facts(dir: PathBuf, product_id: i64) -> Result<Vec<ProductFact>, String> {
    archive_facts(&open_catalog(dir)?, product_id)
}

fn normalize(mut report: Report) -> Result<Report, String> {
    report.title = text(&report.title, "报告标题", 120, true)?;
    if report.title.contains('\n') {
        return Err("报告标题不能换行。".into());
    }
    report.summary = text(&report.summary, "差异摘要", 8000, false)?;
    report.open_questions = text(&report.open_questions, "待核实问题", 4000, false)?;
    match &report.summary_generation {
        Some(generation) => generation.validate()?,
        // Without a generation record there is nothing for these to describe.
        None => {
            report.summary_basis = None;
            report.summary_digest = None;
        }
    }
    for value in [&report.summary_basis, &report.summary_digest]
        .into_iter()
        .flatten()
    {
        if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("模型总结记录无效，请清除模型标记后再保存。".into());
        }
    }

    let own = report
        .subjects
        .iter()
        .filter(|s| s.role == Role::Own)
        .count();
    let others = report.subjects.len().saturating_sub(own);
    if own != 1 || others == 0 || others > MAX_COMPETITORS {
        return Err(format!(
            "需要 1 个本方产品和 1–{MAX_COMPETITORS} 个竞品或参考对象。"
        ));
    }
    let mut names = BTreeSet::new();
    for subject in &mut report.subjects {
        subject.name = text(&subject.name, "对象名称", 120, true)?;
        subject.model = text(&subject.model, "型号", 120, false)?;
        subject.company = text(&subject.company, "企业", 120, false)?;
        subject.website = text(&subject.website, "网址", 300, false)?;
        if !subject.website.is_empty() {
            let url = url::Url::parse(&subject.website)
                .map_err(|_| "网址格式无效，请填写 http(s) 开头的完整地址。".to_string())?;
            if !matches!(url.scheme(), "http" | "https") {
                return Err("网址只支持 http(s)。".into());
            }
        }
        if subject.role != Role::Own && subject.product_id.is_some() {
            return Err("只有本方产品可以关联产品档案。".into());
        }
        // Same name, model and company twice is almost always one object entered twice.
        let identity = format!("{}\n{}", subject_label(subject), subject.company).to_lowercase();
        if !names.insert(identity) {
            return Err(format!(
                "对象「{}」重复，请用型号或企业区分同名对象。",
                subject_label(subject)
            ));
        }
    }

    if report.dimensions.is_empty() || report.dimensions.len() > MAX_DIMENSIONS {
        return Err(format!("对比项需要 1–{MAX_DIMENSIONS} 个。"));
    }
    let mut labels = BTreeSet::new();
    for dimension in &mut report.dimensions {
        dimension.label = text(&dimension.label, "对比项名称", 60, true)?;
        if !labels.insert(dimension.label.to_lowercase()) {
            return Err(format!("对比项「{}」重复。", dimension.label));
        }
    }

    let mut positions = BTreeSet::new();
    let max_day = today();
    for cell in &mut report.cells {
        let subject = report
            .subjects
            .get(cell.subject)
            .ok_or("单元格指向的对象不存在。")?;
        let dimension = report
            .dimensions
            .get(cell.dimension)
            .ok_or("单元格指向的对比项不存在。")?;
        if !positions.insert((cell.subject, cell.dimension)) {
            return Err("同一单元格重复。".into());
        }
        let place = format!("「{} · {}」", subject_label(subject), dimension.label);
        cell.value = text(&cell.value, &format!("{place}内容"), 1000, false)?;
        if cell.status != CellStatus::Known {
            // Unknown stays unknown: no value, price or evidence may be implied.
            if !cell.value.is_empty() || cell.price.is_some() || cell.evidence.is_some() {
                return Err(format!("{place}标为未知或不适用时不能填写内容或来源。"));
            }
            continue;
        }
        let evidence = cell
            .evidence
            .as_mut()
            .ok_or(format!("{place}已知内容必须填写来源、摘录和日期。"))?;
        let snippet = evidence.kind == EvidenceKind::SearchSnippet;
        if snippet {
            if evidence.search_id.is_none() {
                return Err(format!(
                    "{place}不能引用搜索摘要：搜索结果不保存。请读取该网页正文取证，或改用人工录入的来源。"
                ));
            }
        } else {
            // Only a search citation refers to a saved search.
            evidence.search_id = None;
        }
        if evidence.kind == EvidenceKind::WebPage {
            if evidence.page_id.is_none() {
                return Err(format!(
                    "{place}的网页来源缺少对应的读取记录，请从网页正文中引用。"
                ));
            }
        } else {
            evidence.page_id = None;
        }
        // A search result's link may be longer than a hand-typed source.
        // A citation's link stays valid when the user later changes its evidence kind.
        let link = url::Url::parse(evidence.source.trim())
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
        let source_limit = if link { 2048 } else { 300 };
        evidence.source = text(
            &evidence.source,
            &format!("{place}来源"),
            source_limit,
            true,
        )?;
        evidence.excerpt = text(&evidence.excerpt, &format!("{place}来源摘录"), 1000, true)?;
        let date = NaiveDate::parse_from_str(evidence.observed_on.trim(), "%Y-%m-%d")
            .ok()
            .filter(|date| date.year() >= 1)
            .ok_or_else(|| format!("{place}来源日期格式应为 YYYY-MM-DD。"))?;
        if date > max_day {
            return Err(format!("{place}来源日期不能晚于今天。"));
        }
        evidence.observed_on = date.format("%Y-%m-%d").to_string();
        if evidence.kind == EvidenceKind::ProductArchive {
            if subject.role != Role::Own || subject.product_id.is_none() {
                return Err(format!(
                    "{place}只有关联了产品档案的本方产品能使用档案来源。"
                ));
            }
            // The archive holds no prices, and an archive label must not cover typed text.
            if dimension.kind == DimensionKind::Price || cell.value != evidence.excerpt {
                return Err(format!(
                    "{place}产品档案来源只能用于原样带入的文本内容；修改过的内容请改用其他证据类型。"
                ));
            }
        }
        match (dimension.kind, cell.price.as_mut()) {
            (DimensionKind::Price, Some(price)) => {
                let invalid = || format!("{place}价格金额必须是正数，最多 9 位整数和 3 位小数。");
                price.amount = super::positive_decimal(Some(price.amount.clone()))
                    .map_err(|_| invalid())?
                    .ok_or_else(invalid)?;
                price.currency = price.currency.trim().to_uppercase();
                if !CURRENCIES.contains(&price.currency.as_str()) {
                    return Err(format!("{place}币种需为 {}。", CURRENCIES.join("/")));
                }
                price.unit = text(&price.unit, &format!("{place}计价单位"), 40, true)?;
                price.terms = text(&price.terms, &format!("{place}价格条件"), 200, true)?;
                if price.min_quantity == Some(0) {
                    return Err(format!("{place}起订数量需大于 0，或留空表示未知。"));
                }
                if price.tiers.len() > MAX_PRICE_TIERS {
                    return Err(format!("{place}最多再填 {MAX_PRICE_TIERS} 档数量价格。"));
                }
                let mut previous = price.min_quantity;
                for tier in &mut price.tiers {
                    if tier.min_quantity == 0 {
                        return Err(format!("{place}每一档都要填写大于 0 的起订数量。"));
                    }
                    if previous.is_none_or(|q| tier.min_quantity <= q) {
                        return Err(format!(
                            "{place}填写数量阶梯时，第一档起订数量必填，各档数量需逐档增大。"
                        ));
                    }
                    previous = Some(tier.min_quantity);
                    tier.amount = super::positive_decimal(Some(tier.amount.clone()))
                        .map_err(|_| invalid())?
                        .ok_or_else(invalid)?;
                }
            }
            (DimensionKind::Price, None) => {
                return Err(format!("{place}价格需填写金额、币种、单位和条件。"));
            }
            (DimensionKind::Text, Some(_)) => {
                return Err(format!("{place}不是价格项，不能填写价格。"));
            }
            (DimensionKind::Text, None) => {
                if cell.value.is_empty() {
                    return Err(format!("{place}已知内容不能为空。"));
                }
            }
        }
    }
    Ok(report)
}

/// Archive facts are copied verbatim, so they must equal a current field exactly.
fn archive_matches(facts: &[ProductFact], excerpt: &str) -> bool {
    facts
        .iter()
        .any(|fact| fact.value == excerpt || format!("{}：{}", fact.label, fact.value) == excerpt)
}

fn cell_flags(conn: &Connection, report: &Report) -> Result<Vec<CellFlag>, String> {
    let own_facts = match report.subjects.iter().find_map(|s| s.product_id) {
        Some(id) => archive_facts(conn, id).ok(),
        None => None,
    };
    let stale_before = today() - chrono::Duration::days(STALE_AFTER_DAYS);
    Ok(report
        .cells
        .iter()
        .map(|cell| match &cell.evidence {
            Some(e) if e.kind == EvidenceKind::ProductArchive => match &own_facts {
                Some(facts) if archive_matches(facts, &e.excerpt) => CellFlag::Ok,
                _ => CellFlag::ArchiveChanged,
            },
            Some(e) => match NaiveDate::parse_from_str(&e.observed_on, "%Y-%m-%d") {
                Ok(date) if date < stale_before => CellFlag::Stale,
                _ => CellFlag::Ok,
            },
            None => CellFlag::Ok,
        })
        .collect())
}

/// Prices are comparable only under the same currency, unit, terms and quantity tiers.
/// The result never says which price is higher.
pub fn price_checks(report: &Report) -> Vec<PriceCheck> {
    report
        .dimensions
        .iter()
        .enumerate()
        .filter(|(_, d)| d.kind == DimensionKind::Price)
        .map(|(index, _)| {
            let priced: Vec<(&Price, Option<NaiveDate>)> = report
                .cells
                .iter()
                .filter(|c| c.dimension == index && c.status == CellStatus::Known)
                .filter_map(|c| {
                    let date = c
                        .evidence
                        .as_ref()
                        .and_then(|e| NaiveDate::parse_from_str(&e.observed_on, "%Y-%m-%d").ok());
                    c.price.as_ref().map(|p| (p, date))
                })
                .collect();
            let prices: Vec<&Price> = priced.iter().map(|(p, _)| *p).collect();
            let mut reasons = Vec::new();
            if prices.len() < 2 {
                reasons.push("少于两个已知价格，无法比较。".to_string());
            } else {
                let differs = |f: &dyn Fn(&Price) -> String| {
                    prices.iter().map(|p| f(p)).collect::<BTreeSet<_>>().len() > 1
                };
                if differs(&|p| p.currency.to_uppercase()) {
                    reasons.push("币种不同，平台不做汇率换算。".into());
                }
                if differs(&|p| p.unit.to_lowercase()) {
                    reasons.push("计价单位不同。".into());
                }
                if differs(&|p| p.terms.to_lowercase()) {
                    reasons.push("贸易、含税或运费条件不同。".into());
                }
                if prices.iter().any(|p| p.min_quantity.is_none()) {
                    reasons.push("有价格的起订数量未知。".into());
                } else if differs(&|p| format!("{:?}", p.quantities())) {
                    reasons.push("起订数量阶梯不同。".into());
                }
                let dates: Vec<NaiveDate> = priced.iter().filter_map(|(_, d)| *d).collect();
                if let (Some(first), Some(last)) = (dates.iter().min(), dates.iter().max()) {
                    if (*last - *first).num_days() > PRICE_DATE_SPREAD_DAYS {
                        reasons.push(format!(
                            "价格采集日期相差超过 {PRICE_DATE_SPREAD_DAYS} 天。"
                        ));
                    }
                }
            }
            PriceCheck {
                dimension: index,
                comparable: reasons.is_empty(),
                reasons,
            }
        })
        .collect()
}

fn view(conn: &Connection, id: i64) -> Result<ReportView, String> {
    let (revision, data, created_at, updated_at): (i64, String, String, String) = conn
        .query_row(
            "SELECT revision,data,created_at,updated_at FROM competitor_reports WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("竞品报告不存在，请刷新。")?;
    let report: Report =
        serde_json::from_str(&data).map_err(|_| "竞品报告数据已损坏，无法读取。".to_string())?;
    let summary_state = report.summary_generation.as_ref().map(|_| SummaryState {
        edited: report.summary_digest.as_deref() != Some(summary_digest(&report.summary).as_str()),
        outdated: report.summary_basis.as_deref() != Some(report_basis(&report).as_str()),
    });
    Ok(ReportView {
        id,
        revision,
        cell_flags: cell_flags(conn, &report)?,
        price_checks: price_checks(&report),
        summary_state,
        report,
        created_at,
        updated_at,
    })
}

pub fn list_reports(dir: PathBuf) -> Result<Vec<ReportView>, String> {
    let mut connection = open_catalog(dir)?;
    let conn = connection.transaction().map_err(db_error)?;
    let ids = conn
        .prepare("SELECT id FROM competitor_reports ORDER BY updated_at DESC,id DESC")
        .map_err(db_error)?
        .query_map([], |r| r.get::<_, i64>(0))
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    ids.into_iter().map(|id| view(&conn, id)).collect()
}

pub fn save_report(dir: PathBuf, input: SaveInput) -> Result<ReportView, String> {
    if input.request_key.len() < 16
        || input.request_key.len() > 80
        || !input
            .request_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("保存标识无效，请重新打开报告。".into());
    }
    let report = normalize(input.report)?;
    let data = serde_json::to_string(&report).map_err(|_| "无法编码竞品报告。".to_string())?;
    let payload_hash = digest(&data);
    let mut conn = open_catalog(dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    if input.id.is_none() {
        let existing: Option<(i64, String)> = tx
            .query_row(
                "SELECT id,payload_hash FROM competitor_reports WHERE request_key=?1",
                [&input.request_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        if let Some((id, old_hash)) = existing {
            if old_hash != payload_hash {
                return Err("此报告已保存，请刷新记录后再编辑。".into());
            }
            return view(&tx, id);
        }
    }
    let previous = input.id.and_then(|id| view(&tx, id).ok());
    // A stale or deleted report is refused by the update below with its own message.
    let current = input.id.is_none()
        || previous
            .as_ref()
            .is_some_and(|v| Some(v.revision) == input.expected_revision);
    if current {
        search::verify_citations(&tx, &report, previous.as_ref().map(|v| &v.report))?;
        pages::verify_citations(&tx, &report, previous.as_ref().map(|v| &v.report))?;
    }
    // Archive facts must match the archive at save time; later drift is flagged on read.
    if let Some(product_id) = report.subjects.iter().find_map(|s| s.product_id) {
        let facts = archive_facts(&tx, product_id)?;
        let mismatch = report.cells.iter().any(|c| {
            c.evidence.as_ref().is_some_and(|e| {
                e.kind == EvidenceKind::ProductArchive && !archive_matches(&facts, &e.excerpt)
            })
        });
        if mismatch {
            return Err("产品档案来源与当前档案不一致，请重新带入档案事实。".into());
        }
    }
    let (count, used): (i64, i64) = tx
        .query_row(
            "SELECT count(*),COALESCE(sum(length(CAST(data AS BLOB))),0) FROM competitor_reports",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_error)?;
    let previous_size = match input.id {
        Some(id) => tx
            .query_row(
                "SELECT length(CAST(data AS BLOB)) FROM competitor_reports WHERE id=?1",
                [id],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or("竞品报告已删除，请刷新。")?,
        None => 0,
    };
    if (input.id.is_none() && count >= MAX_REPORTS)
        || used - previous_size + data.len() as i64 > MAX_REPORT_BYTES
    {
        return Err("竞品报告达到 200 份或 5 MiB 上限，请先主动删除不需要的报告。".into());
    }
    let id = match input.id {
        Some(id) => {
            let changed = tx
                .execute(
                    "UPDATE competitor_reports SET data=?1,payload_hash=?2,revision=revision+1,
                     updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?3 AND revision=?4",
                    params![data, payload_hash, id, input.expected_revision],
                )
                .map_err(db_error)?;
            if changed == 0 {
                return Err("报告已在别处修改，本次修改未保存。请先复制需要保留的内容，取消后重新打开最新版本。".into());
            }
            id
        }
        None => {
            tx.execute(
                "INSERT INTO competitor_reports(request_key,payload_hash,data) VALUES(?1,?2,?3)",
                params![input.request_key, payload_hash, data],
            )
            .map_err(db_error)?;
            tx.last_insert_rowid()
        }
    };
    let result = view(&tx, id)?;
    tx.commit().map_err(db_error)?;
    Ok(result)
}

/// What the model sees: known cells only, labelled by subject and dimension, plus the
/// platform's price checks. Websites, archive ids and source excerpts are not sent.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryContext {
    /// Fingerprint of what was summarised; not sent.
    #[serde(skip)]
    pub basis: String,
    pub title: String,
    pub subjects: Vec<SummarySubject>,
    pub cells: Vec<SummaryCell>,
    pub unknown_cells: Vec<String>,
    pub price_checks: Vec<SummaryPriceCheck>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummarySubject {
    pub label: String,
    pub company: String,
    pub role: Role,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCell {
    pub id: usize,
    pub subject: String,
    pub dimension: String,
    pub value: String,
    pub evidence: String,
    pub observed_on: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag: Option<String>,
    /// Set by the platform for price cells whose dimension is not comparable.
    #[serde(skip)]
    pub price_not_comparable: bool,
    #[serde(skip)]
    pub is_price: bool,
    /// The price lists several quantity tiers.
    #[serde(skip)]
    pub tiered: bool,
}

impl SummaryCell {
    /// A pseudo-cell holding only text, for checking gaps against unknown-cell names.
    pub fn label_only(text: &str) -> Self {
        Self {
            id: 0,
            subject: String::new(),
            dimension: String::new(),
            value: text.to_string(),
            evidence: String::new(),
            observed_on: String::new(),
            flag: None,
            price_not_comparable: false,
            is_price: false,
            tiered: false,
        }
    }
}

pub fn summary_digest(text: &str) -> String {
    digest(text)
}

/// Everything a summary is built from, except dates that only age.
fn report_basis(report: &Report) -> String {
    let basis = serde_json::json!([
        report.title,
        report.subjects,
        report.dimensions,
        report.cells
    ]);
    digest(&basis.to_string())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryPriceCheck {
    pub dimension: String,
    pub comparable: bool,
    pub reasons: Vec<String>,
}

const MAX_SUMMARY_CONTEXT_BYTES: usize = 48 * 1024;

fn evidence_label(kind: EvidenceKind) -> &'static str {
    match kind {
        EvidenceKind::Verified => "已核实事实",
        EvidenceKind::Marketing => "营销自述",
        EvidenceKind::UserMaterial => "用户材料",
        EvidenceKind::ProductArchive => "本方产品档案",
        EvidenceKind::SearchSnippet => "搜索摘要（未读取网站）",
        EvidenceKind::WebPage => "网页正文（未核实）",
    }
}

fn cell_text(cell: &Cell) -> String {
    match &cell.price {
        Some(p) => format!(
            "{} {} / {}，起订 {}，{}{}",
            p.amount,
            p.currency,
            p.unit,
            p.min_quantity
                .map_or_else(|| "未知".to_string(), |q| q.to_string()),
            p.terms,
            p.tiers
                .iter()
                .map(|t| format!("；起订 {} 为 {} {}", t.min_quantity, t.amount, p.currency))
                .collect::<String>()
        ),
        None => cell.value.clone(),
    }
}

/// Reads the saved report the user is looking at; refuses if it changed since.
pub fn prepare_summary(
    dir: PathBuf,
    id: i64,
    expected_revision: i64,
) -> Result<SummaryContext, String> {
    let conn = open_catalog(dir)?;
    let saved = view(&conn, id)?;
    if saved.revision != expected_revision {
        return Err("报告已在别处修改，请重新打开最新版本后再生成。".into());
    }
    let report = &saved.report;
    let labels: Vec<String> = report.subjects.iter().map(subject_label).collect();
    let not_comparable: BTreeSet<usize> = saved
        .price_checks
        .iter()
        .filter(|c| !c.comparable)
        .map(|c| c.dimension)
        .collect();
    let mut cells = Vec::new();
    let mut unknown_cells = Vec::new();
    for (cell, flag) in report.cells.iter().zip(&saved.cell_flags) {
        let (Some(subject), Some(dimension)) = (
            labels.get(cell.subject),
            report.dimensions.get(cell.dimension),
        ) else {
            continue;
        };
        match (cell.status, &cell.evidence) {
            (CellStatus::Known, Some(evidence)) => cells.push(SummaryCell {
                id: cells.len() + 1,
                subject: subject.clone(),
                dimension: dimension.label.clone(),
                value: cell_text(cell),
                evidence: evidence_label(evidence.kind).into(),
                observed_on: evidence.observed_on.clone(),
                flag: match flag {
                    CellFlag::Ok => None,
                    CellFlag::Stale => Some("可能过期".into()),
                    CellFlag::ArchiveChanged => Some("产品档案已变化".into()),
                },
                price_not_comparable: dimension.kind == DimensionKind::Price
                    && not_comparable.contains(&cell.dimension),
                is_price: dimension.kind == DimensionKind::Price,
                tiered: cell.price.as_ref().is_some_and(|p| !p.tiers.is_empty()),
            }),
            (CellStatus::Unknown, _) => {
                unknown_cells.push(format!("{subject} · {}", dimension.label))
            }
            _ => {}
        }
    }
    if cells.is_empty() {
        return Err("报告还没有已知单元格，无法生成差异总结。".into());
    }
    let context = SummaryContext {
        basis: report_basis(report),
        title: report.title.clone(),
        subjects: report
            .subjects
            .iter()
            .zip(&labels)
            .map(|(s, label)| SummarySubject {
                label: label.clone(),
                company: s.company.clone(),
                role: s.role,
            })
            .collect(),
        cells,
        unknown_cells,
        price_checks: saved
            .price_checks
            .iter()
            .map(|c| SummaryPriceCheck {
                dimension: report.dimensions[c.dimension].label.clone(),
                comparable: c.comparable,
                reasons: c.reasons.clone(),
            })
            .collect(),
    };
    let size = serde_json::to_vec(&context).map_or(usize::MAX, |v| v.len());
    if size > MAX_SUMMARY_CONTEXT_BYTES {
        return Err("报告内容超过 48 KiB，无法发送给模型。请减少对比项或缩短单元格内容。".into());
    }
    Ok(context)
}

pub fn delete_report(dir: PathBuf, id: i64) -> Result<(), String> {
    open_catalog(dir)?
        .execute("DELETE FROM competitor_reports WHERE id=?1", [id])
        .map_err(db_error)?;
    Ok(())
}

#[cfg(test)]
mod tests;
