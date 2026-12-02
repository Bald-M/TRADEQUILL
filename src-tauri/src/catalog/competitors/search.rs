//! Public web search as evidence for competitor cells (#25).
//!
//! A search sends only the query the user reviewed. Results are saved as a snapshot of
//! plain-text titles, links and snippets; websites are never opened. A cell may cite a
//! snapshot only with an exact excerpt of one of its results.

use super::{subject_label, Cell, CellStatus, Evidence, EvidenceKind, Report};
use crate::{
    ai::generation::is_whole_excerpt,
    catalog::{db_error, open_catalog},
    leads::evaluation::plain_text,
    search::{SearchReport, WebQuery},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const RESULTS_PER_SEARCH: usize = 10;
const MAX_QUERY_CHARS: usize = 300;
/// Older snapshots are dropped; evidence already saved in a report keeps its excerpt.
const MAX_SNAPSHOTS: i64 = 100;
const RECENT_SNAPSHOTS: i64 = 20;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubjectInput {
    pub name: String,
    pub model: String,
    pub company: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitorSearchInput {
    pub subject: SubjectInput,
    /// The query the user reviewed and possibly edited; sent as shown.
    pub query: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotResult {
    pub title: String,
    pub url: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: i64,
    pub subject: String,
    pub query: String,
    pub retrieved_at: String,
    pub results: Vec<SnapshotResult>,
    /// Results dropped because their link was not a public https page.
    pub omitted_results: usize,
}

/// schema 11: saved competitor searches.
pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE competitor_searches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            subject TEXT NOT NULL,
            query TEXT NOT NULL,
            retrieved_at TEXT NOT NULL,
            results TEXT NOT NULL,
            omitted_results INTEGER NOT NULL
         );",
    )
}

fn field(value: &str, label: &str, required: bool) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() && required {
        return Err(format!("请先填写{label}再搜索。"));
    }
    if value.chars().count() > 120 || value.chars().any(char::is_control) {
        return Err(format!("{label}过长或包含无效字符。"));
    }
    Ok(value.to_string())
}

/// Quoted search terms; quotes and minus signs in a name cannot become operators.
fn term(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|c| if c == '"' { ' ' } else { c })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_start_matches('-').trim().to_string();
    if clean.is_empty() {
        String::new()
    } else {
        format!("\"{clean}\"")
    }
}

pub fn build_query(subject: &SubjectInput) -> Result<String, String> {
    let name = field(&subject.name, "对象名称", true)?;
    let model = field(&subject.model, "型号", false)?;
    let company = field(&subject.company, "企业", false)?;
    let query = [name, model, company]
        .iter()
        .map(|part| term(part))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        return Err("对象名称里没有可搜索的文字。".into());
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(format!(
            "生成的搜索语句超过 {MAX_QUERY_CHARS} 字符，请缩短名称或企业。"
        ));
    }
    Ok(query)
}

pub fn web_query(input: &CompetitorSearchInput) -> Result<(String, WebQuery), String> {
    let subject = subject_text(&input.subject)?;
    let query = input.query.trim();
    if query.is_empty()
        || query.chars().count() > MAX_QUERY_CHARS
        || query.chars().any(char::is_control)
    {
        return Err(format!(
            "搜索语句不能为空，不能超过 {MAX_QUERY_CHARS} 字符或换行。"
        ));
    }
    Ok((
        subject,
        WebQuery {
            q: query.to_string(),
            count: RESULTS_PER_SEARCH,
            country: None,
            web_only: true,
        },
    ))
}

fn subject_text(subject: &SubjectInput) -> Result<String, String> {
    let name = field(&subject.name, "对象名称", true)?;
    let model = field(&subject.model, "型号", false)?;
    Ok(if model.is_empty() {
        name
    } else {
        format!("{name} {model}")
    })
}

/// Saves a completed search and returns it with its new id.
pub fn record(
    dir: PathBuf,
    subject: String,
    query: String,
    report: SearchReport,
) -> Result<Snapshot, String> {
    let mut conn = open_catalog(dir)?;
    let results: Vec<SnapshotResult> = report
        .results
        .into_iter()
        .map(|r| SnapshotResult {
            title: plain_text(&r.title),
            url: r.url,
            description: plain_text(&r.description),
        })
        .collect();
    let tx = conn.transaction().map_err(db_error)?;
    tx.execute(
        "INSERT INTO competitor_searches(subject,query,retrieved_at,results,omitted_results)
         VALUES(?1,?2,?3,?4,?5)",
        params![
            subject,
            query,
            report.retrieved_at,
            serde_json::to_string(&results).map_err(|_| "无法保存搜索结果。")?,
            i64::try_from(report.omitted_results).unwrap_or(i64::MAX),
        ],
    )
    .map_err(db_error)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "DELETE FROM competitor_searches WHERE id NOT IN
           (SELECT id FROM competitor_searches ORDER BY id DESC LIMIT ?1)",
        [MAX_SNAPSHOTS],
    )
    .map_err(db_error)?;
    let snapshot = read(&tx, id)?.ok_or("搜索结果保存失败。")?;
    tx.commit().map_err(db_error)?;
    Ok(snapshot)
}

fn read(conn: &Connection, id: i64) -> Result<Option<Snapshot>, String> {
    conn.query_row(
        "SELECT id,subject,query,retrieved_at,results,omitted_results FROM competitor_searches
         WHERE id=?1",
        [id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
            ))
        },
    )
    .optional()
    .map_err(db_error)?
    .map(|(id, subject, query, retrieved_at, results, omitted)| {
        Ok(Snapshot {
            id,
            subject,
            query,
            retrieved_at,
            results: serde_json::from_str(&results)
                .map_err(|_| "已保存的搜索结果无法读取。".to_string())?,
            omitted_results: usize::try_from(omitted).unwrap_or(0),
        })
    })
    .transpose()
}

/// The newest snapshots, newest first.
pub fn list(dir: PathBuf) -> Result<Vec<Snapshot>, String> {
    let conn = open_catalog(dir)?;
    let ids = conn
        .prepare("SELECT id FROM competitor_searches ORDER BY id DESC LIMIT ?1")
        .map_err(db_error)?
        .query_map([RECENT_SNAPSHOTS], |r| r.get::<_, i64>(0))
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    Ok(ids
        .into_iter()
        .filter_map(|id| read(&conn, id).ok().flatten())
        .collect())
}

/// The local date of a snapshot, which is the evidence date of anything cited from it.
pub fn local_date(retrieved_at: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(retrieved_at)
        .ok()
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .date_naive()
                .format("%Y-%m-%d")
                .to_string()
        })
}

/// Checks cells that cite a saved search: the excerpt must come from the cited result
/// and the date must be the search date. A citation already saved in this report
/// stays valid after its snapshot is dropped.
pub fn verify_citations(
    tx: &Connection,
    report: &Report,
    previous: Option<&Report>,
) -> Result<(), String> {
    for cell in &report.cells {
        let Some(evidence) = cell
            .evidence
            .as_ref()
            .filter(|e| cell.status == CellStatus::Known && e.kind == EvidenceKind::SearchSnippet)
        else {
            continue;
        };
        if previous.is_some_and(|p| already_saved(p, evidence)) {
            continue;
        }
        let place = place(report, cell);
        let id = evidence.search_id.ok_or(format!(
            "{place}的搜索摘要缺少对应的搜索记录，请重新从结果中引用。"
        ))?;
        let snapshot = read(tx, id)?.ok_or(format!(
            "{place}引用的搜索记录已被清理，请重新搜索后引用，或改用其他证据类型。"
        ))?;
        let result = snapshot
            .results
            .iter()
            .find(|r| r.url == evidence.source)
            .ok_or(format!("{place}的来源链接不在所引的搜索结果里。"))?;
        if !is_whole_excerpt(&result.title, &evidence.excerpt)
            && !is_whole_excerpt(&result.description, &evidence.excerpt)
        {
            return Err(format!(
                "{place}的摘录不是所引搜索结果的原文，请重新引用，或改用其他证据类型。"
            ));
        }
        if local_date(&snapshot.retrieved_at).as_deref() != Some(evidence.observed_on.as_str()) {
            return Err(format!("{place}的日期必须是该次搜索的日期。"));
        }
    }
    Ok(())
}

fn already_saved(previous: &Report, evidence: &Evidence) -> bool {
    previous
        .cells
        .iter()
        .filter_map(|c| c.evidence.as_ref())
        .any(|e| e == evidence)
}

fn place(report: &Report, cell: &Cell) -> String {
    let subject = report
        .subjects
        .get(cell.subject)
        .map(subject_label)
        .unwrap_or_default();
    let dimension = report
        .dimensions
        .get(cell.dimension)
        .map(|d| d.label.as_str())
        .unwrap_or_default();
    format!("「{subject} · {dimension}」")
}
