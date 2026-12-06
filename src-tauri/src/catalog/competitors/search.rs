//! Public web search as evidence for competitor cells (#25).
//!
//! A search sends only the query the user reviewed; websites are never opened. The search
//! service is used without result-storage rights (#17), so results are held in this process
//! only and never written to SQLite. They help find a page: evidence comes from reading the
//! page or from what the user enters. Search-snippet citations saved before schema 14 stay
//! in their reports; new ones are refused.

use super::{subject_label, Cell, CellStatus, Evidence, EvidenceKind, Report, Subject};
use crate::{
    leads::evaluation::plain_text,
    search::{SearchReport, WebQuery},
};
use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicI64, Ordering},
        Mutex,
    },
};

const RESULTS_PER_SEARCH: usize = 10;
const MAX_QUERY_CHARS: usize = 300;
/// Brave accepts at most 50 words per query.
const MAX_QUERY_WORDS: usize = 50;
/// Searches held in memory per workspace; older ones are dropped.
const RECENT_SNAPSHOTS: usize = 20;

static NEXT_SEARCH: AtomicI64 = AtomicI64::new(1);
/// Newest last, per workspace directory.
static SEARCHES: Mutex<Vec<(PathBuf, Snapshot)>> = Mutex::new(Vec::new());

fn held() -> std::sync::MutexGuard<'static, Vec<(PathBuf, Snapshot)>> {
    SEARCHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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

/// schema 11: saved competitor searches (dropped again in schema 14).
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

/// schema 14: search results are no longer stored (#17).
pub(crate) fn migrate_without_results(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("DROP TABLE competitor_searches;")
}

fn field(value: &str, label: &str, required: bool) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() && required {
        return Err(format!("请先填写{label}。"));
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

/// Holds a completed search in memory and returns it with its new id.
pub fn record(
    dir: PathBuf,
    subject: SubjectInput,
    query: String,
    report: SearchReport,
) -> Result<Snapshot, String> {
    let snapshot = Snapshot {
        id: NEXT_SEARCH.fetch_add(1, Ordering::Relaxed),
        name: subject.name,
        model: subject.model,
        company: subject.company,
        query,
        retrieved_at: report.retrieved_at,
        results: report
            .results
            .into_iter()
            .map(|r| SnapshotResult {
                title: plain_text(&r.title),
                directory: crate::leads::is_directory(&r.url),
                description: plain_text(&r.description),
                url: r.url,
            })
            .collect(),
        omitted_results: report.omitted_results,
    };
    let mut searches = held();
    searches.push((dir.clone(), snapshot.clone()));
    let mine = searches.iter().filter(|(d, _)| *d == dir).count();
    let mut excess = mine.saturating_sub(RECENT_SNAPSHOTS);
    searches.retain(|(d, _)| {
        let drop = *d == dir && excess > 0;
        excess -= usize::from(drop);
        !drop
    });
    Ok(snapshot)
}

/// Searches of this run, newest first; nothing survives a restart.
pub fn list(dir: PathBuf) -> Result<Vec<Snapshot>, String> {
    Ok(held_for(&dir))
}

fn held_for(dir: &Path) -> Vec<Snapshot> {
    held()
        .iter()
        .rev()
        .filter(|(d, _)| d == dir)
        .map(|(_, s)| s.clone())
        .collect()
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

/// Search snippets cannot be cited any more: only a citation saved before schema 14,
/// unchanged and for the same subject, is kept.
pub fn verify_citations(
    _tx: &Connection,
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
        return Err(format!(
            "{}不能引用搜索摘要：搜索结果不保存。请读取该网页正文取证，或改用人工录入的来源。",
            place(report, cell)
        ));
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
