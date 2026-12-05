//! Public pages the user chose to read as evidence for competitor cells (#25).
//!
//! A read keeps the page's plain text as a snapshot for one subject. A cell may cite it
//! only with an exact excerpt of that text.

use super::{
    search::{already_saved, local_date, place, same_identity, SubjectInput},
    CellStatus, EvidenceKind, Report,
};
use crate::{
    ai::generation::is_whole_excerpt,
    catalog::{db_error, open_catalog},
    pages::{Page, PageRuntime, Read},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Older snapshots are dropped; evidence already saved in a report keeps its excerpt.
const MAX_SNAPSHOTS: i64 = 50;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInput {
    pub subject: SubjectInput,
    /// The address the user reviewed; nothing else is visited except same-site redirects.
    pub url: String,
    /// Generated per UI read; a stale cancellation must not cancel a newer request.
    pub request_id: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PageSnapshot {
    pub id: i64,
    pub name: String,
    pub model: String,
    pub company: String,
    pub url: String,
    pub title: String,
    pub text: String,
    /// The page was longer than what is kept.
    pub truncated: bool,
    /// A platform or directory page, which is not one company's own site.
    pub directory: bool,
    pub retrieved_at: String,
}

/// schema 13: text snapshots of pages the user read.
pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE competitor_pages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            model TEXT NOT NULL,
            company TEXT NOT NULL,
            url TEXT NOT NULL,
            title TEXT NOT NULL,
            text TEXT NOT NULL,
            truncated INTEGER NOT NULL,
            retrieved_at TEXT NOT NULL
         );",
    )
}

/// The request stays cancellable while waiting for the data gate and staging SQL.
pub fn record_read(
    dir: PathBuf,
    subject: SubjectInput,
    read: Read,
    runtime: &PageRuntime,
) -> Result<PageSnapshot, String> {
    let result = record_with_commit(dir, subject, read.page(), |tx| {
        runtime.complete(&read, || tx.commit().map_err(db_error))
    });
    runtime.finish(read.id());
    result
}

#[cfg(test)]
pub fn record(dir: PathBuf, subject: SubjectInput, page: Page) -> Result<PageSnapshot, String> {
    record_with_commit(dir, subject, &page, |tx| tx.commit().map_err(db_error))
}

fn record_with_commit(
    dir: PathBuf,
    subject: SubjectInput,
    page: &Page,
    commit: impl FnOnce(Transaction<'_>) -> Result<(), String>,
) -> Result<PageSnapshot, String> {
    let mut conn = open_catalog(dir)?;
    let tx = conn.transaction().map_err(db_error)?;
    tx.execute(
        "INSERT INTO competitor_pages
           (name,model,company,url,title,text,truncated,retrieved_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            subject.name,
            subject.model,
            subject.company,
            page.url,
            page.title,
            page.text,
            page.truncated,
            page.retrieved_at,
        ],
    )
    .map_err(db_error)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "DELETE FROM competitor_pages WHERE id NOT IN
           (SELECT id FROM competitor_pages ORDER BY id DESC LIMIT ?1)",
        [MAX_SNAPSHOTS],
    )
    .map_err(db_error)?;
    let snapshot = read(&tx, id)?.ok_or("网页保存失败。")?;
    commit(tx)?;
    Ok(snapshot)
}

const COLUMNS: &str = "id,name,model,company,url,title,text,truncated,retrieved_at";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PageSnapshot> {
    let url: String = r.get(4)?;
    Ok(PageSnapshot {
        id: r.get(0)?,
        name: r.get(1)?,
        model: r.get(2)?,
        company: r.get(3)?,
        directory: crate::leads::is_directory(&url),
        url,
        title: r.get(5)?,
        text: r.get(6)?,
        truncated: r.get(7)?,
        retrieved_at: r.get(8)?,
    })
}

fn read(conn: &Connection, id: i64) -> Result<Option<PageSnapshot>, String> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM competitor_pages WHERE id=?1"),
        [id],
        row,
    )
    .optional()
    .map_err(db_error)
}

/// The pages read for one subject, newest first.
pub fn list(dir: PathBuf, subject: SubjectInput) -> Result<Vec<PageSnapshot>, String> {
    let subject = subject.checked()?;
    let conn = open_catalog(dir)?;
    let mut statement = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM competitor_pages
             WHERE name=?1 AND model=?2 AND company=?3 ORDER BY id DESC"
        ))
        .map_err(db_error)?;
    let rows = statement
        .query_map(params![subject.name, subject.model, subject.company], row)
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error);
    rows
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Checks cells that cite a page: it must have been read for that very subject, the
/// excerpt must be page text and the date must be the day it was read. A citation already
/// saved for the same subject stays valid after its snapshot is dropped.
pub fn verify_citations(
    tx: &Connection,
    report: &Report,
    previous: Option<&Report>,
) -> Result<(), String> {
    for cell in &report.cells {
        let Some(evidence) = cell
            .evidence
            .as_ref()
            .filter(|e| cell.status == CellStatus::Known && e.kind == EvidenceKind::WebPage)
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
        let id = evidence.page_id.ok_or(format!(
            "{place}的网页来源缺少对应的读取记录，请重新从网页正文中引用。"
        ))?;
        let page = read(tx, id)?.ok_or(format!(
            "{place}引用的网页记录已被清理，请重新读取后引用，或改用其他证据类型。"
        ))?;
        if !same_identity((&page.name, &page.model, &page.company), subject) {
            return Err(format!(
                "{place}引用的网页不是为这个对象读取的（名称、型号、企业须一致），请重新读取后引用。"
            ));
        }
        if page.url != evidence.source {
            return Err(format!("{place}的来源链接与所引网页不一致。"));
        }
        // Line breaks come from the page's layout, so a quote may span them.
        if !is_whole_excerpt(&one_line(&page.text), &one_line(&evidence.excerpt)) {
            return Err(format!(
                "{place}的摘录不是所引网页的原文，请重新引用，或改用其他证据类型。"
            ));
        }
        let day = local_date(&page.retrieved_at).unwrap_or_default();
        if day != evidence.observed_on {
            return Err(format!("{place}的日期必须是读取网页的日期 {day}。"));
        }
    }
    Ok(())
}
