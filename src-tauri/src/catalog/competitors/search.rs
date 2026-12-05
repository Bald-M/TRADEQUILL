//! Public web search as evidence for competitor cells (#25).
//!
//! A search sends only the query the user reviewed. Results are saved as a snapshot of
//! plain-text titles, links and snippets; websites are never opened. A cell may cite a
//! snapshot only with an exact excerpt of one of its results.

use super::{subject_label, Cell, CellStatus, Evidence, EvidenceKind, Report, Subject};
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
/// Brave accepts at most 50 words per query.
const MAX_QUERY_WORDS: usize = 50;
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

impl SubjectInput {
    /// Trimmed and checked; the three together identify whose results a search is.
    pub(crate) fn checked(&self) -> Result<Self, String> {
        Ok(Self {
            name: field(&self.name, "对象名称", true)?,
            model: field(&self.model, "型号", false)?,
            company: field(&self.company, "企业", false)?,
        })
    }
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
    /// A platform or directory page, which is not one company's own site.
    pub directory: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: i64,
    pub name: String,
    pub model: String,
    pub company: String,
    pub query: String,
    pub retrieved_at: String,
    pub results: Vec<SnapshotResult>,
    /// Rows dropped for having no title, no public https link, or being over the limit.
    pub omitted_results: usize,
}

/// schema 11: saved competitor searches.
pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE competitor_searches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            model TEXT NOT NULL,
            company TEXT NOT NULL,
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
        .map(|c| {
            if matches!(c, '"' | '“' | '”') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_start_matches('-').trim();
    if clean.is_empty() {
        String::new()
    } else {
        format!("\"{clean}\"")
    }
}

fn check_length(query: &str) -> Result<(), String> {
    if query.chars().count() > MAX_QUERY_CHARS || query.split_whitespace().count() > MAX_QUERY_WORDS
    {
        return Err(format!(
            "搜索语句不能超过 {MAX_QUERY_CHARS} 字符或 {MAX_QUERY_WORDS} 个词，请缩短。"
        ));
    }
    Ok(())
}

pub fn build_query(subject: &SubjectInput) -> Result<String, String> {
    let subject = subject.checked()?;
    let query = [&subject.name, &subject.model, &subject.company]
        .into_iter()
        .map(|part| term(part))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        return Err("对象名称里没有可搜索的文字。".into());
    }
    check_length(&query)?;
    Ok(query)
}

pub fn web_query(input: &CompetitorSearchInput) -> Result<(SubjectInput, WebQuery), String> {
    let subject = input.subject.checked()?;
    let query = input.query.trim();
    if query.is_empty() || query.chars().any(char::is_control) {
        return Err("搜索语句不能为空或换行。".into());
    }
    check_length(query)?;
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

/// Saves a completed search and returns it with its new id.
pub fn record(
    dir: PathBuf,
    subject: SubjectInput,
    query: String,
    report: SearchReport,
) -> Result<Snapshot, String> {
    let mut conn = open_catalog(dir)?;
    let results: Vec<SnapshotResult> = report
        .results
        .into_iter()
        .map(|r| SnapshotResult {
            title: plain_text(&r.title),
            directory: crate::leads::is_directory(&r.url),
            description: plain_text(&r.description),
            url: r.url,
        })
        .collect();
    let tx = conn.transaction().map_err(db_error)?;
    tx.execute(
        "INSERT INTO competitor_searches
           (name,model,company,query,retrieved_at,results,omitted_results)
         VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            subject.name,
            subject.model,
            subject.company,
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
        "SELECT id,name,model,company,query,retrieved_at,omitted_results,results
         FROM competitor_searches WHERE id=?1",
        [id],
        |r| {
            Ok((
                Snapshot {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    model: r.get(2)?,
                    company: r.get(3)?,
                    query: r.get(4)?,
                    retrieved_at: r.get(5)?,
                    omitted_results: usize::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
                    results: Vec::new(),
                },
                r.get::<_, String>(7)?,
            ))
        },
    )
    .optional()
    .map_err(db_error)?
    .map(|(snapshot, results)| {
        Ok(Snapshot {
            results: serde_json::from_str(&results)
                .map_err(|_| "已保存的搜索结果无法读取。".to_string())?,
            ..snapshot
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

/// Checks cells that cite a saved search: it must be a search for that very subject, the
/// excerpt must come from the cited result and the date must be the search date. A
/// citation already saved for the same subject stays valid after its snapshot is dropped.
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
        let Some(subject) = report.subjects.get(cell.subject) else {
            continue;
        };
        if previous.is_some_and(|p| already_saved(p, cell, subject, evidence)) {
            continue;
        }
        let place = place(report, cell);
        let id = evidence.search_id.ok_or(format!(
            "{place}的搜索摘要缺少对应的搜索记录，请重新从结果中引用。"
        ))?;
        let snapshot = read(tx, id)?.ok_or(format!(
            "{place}引用的搜索记录已被清理，请重新搜索后引用，或改用其他证据类型。"
        ))?;
        if !same_identity(
            (&snapshot.name, &snapshot.model, &snapshot.company),
            subject,
        ) {
            return Err(format!(
                "{place}引用的搜索不是针对这个对象（名称、型号、企业须一致），请重新搜索后引用。"
            ));
        }
        let same_link: Vec<&SnapshotResult> = snapshot
            .results
            .iter()
            .filter(|r| r.url == evidence.source)
            .collect();
        if same_link.is_empty() {
            return Err(format!("{place}的来源链接不在所引的搜索结果里。"));
        }
        if !same_link.iter().any(|r| {
            is_whole_excerpt(&r.title, &evidence.excerpt)
                || is_whole_excerpt(&r.description, &evidence.excerpt)
        }) {
            return Err(format!(
                "{place}的摘录不是所引搜索结果的原文，请重新引用，或改用其他证据类型。"
            ));
        }
        let day = local_date(&snapshot.retrieved_at).unwrap_or_default();
        if day != evidence.observed_on {
            return Err(format!("{place}的日期必须是该次搜索的日期 {day}。"));
        }
    }
    Ok(())
}

pub(super) fn same_identity((name, model, company): (&str, &str, &str), subject: &Subject) -> bool {
    name == subject.name && model == subject.model && company == subject.company
}

/// The same citation was saved for this subject: at the same position (it may have been
/// renamed since) or under the same identity (other subjects may have been removed).
pub(super) fn already_saved(
    previous: &Report,
    cell: &Cell,
    subject: &Subject,
    evidence: &Evidence,
) -> bool {
    previous.cells.iter().any(|c| {
        c.evidence.as_ref() == Some(evidence)
            && (c.subject == cell.subject
                || previous
                    .subjects
                    .get(c.subject)
                    .is_some_and(|s| same_identity((&s.name, &s.model, &s.company), subject)))
    })
}

pub(super) fn place(report: &Report, cell: &Cell) -> String {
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
