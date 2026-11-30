//! User-reviewed answer drafts and strictly scoped context preparation.
//! This module never reads customer, supplier or cost data.

use super::{db_error, open_catalog, read_pages, read_summaries, read_summary};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::PathBuf};

const MAX_SOURCES: usize = 40;
const MAX_ANSWERS: i64 = 200;
const MAX_ANSWER_BYTES: i64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub product_ids: Vec<i64>,
    pub document_ids: Vec<i64>,
    pub include_general: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Reference {
    Product {
        product_id: i64,
        field: String,
    },
    Document {
        document_id: i64,
        version: i64,
        page: i64,
    },
}

impl Reference {
    fn key(&self) -> String {
        match self {
            Self::Product { product_id, field } => format!("product/{product_id}/{field}"),
            Self::Document {
                document_id,
                version,
                page,
            } => format!("document/{document_id}/{version}/{page}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub reference: Reference,
    pub fingerprint: String,
    pub title: String,
    pub text: String,
    pub source: String,
    pub conflict_note: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindInput {
    pub question: String,
    pub scope: Scope,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Findings {
    pub sources: Vec<Source>,
    pub reached_limit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub reference: Reference,
    pub fingerprint: String,
    pub quote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Citation {
    #[serde(flatten)]
    pub selection: Selection,
    pub title: String,
    pub source: String,
    pub captured_at: String,
    pub conflict_note: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ReferenceState {
    Current,
    Deleted,
    Archived,
    OldVersion,
    Changed,
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<crate::ai::generation::Metadata>,
    pub origin: Origin,
    pub question: String,
    pub body: String,
    pub scope: Scope,
    pub citations: Vec<Citation>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub id: i64,
    pub revision: i64,
    #[serde(flatten)]
    pub draft: Draft,
    pub reference_states: Vec<ReferenceState>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveInput {
    #[serde(default)]
    pub generation: Option<crate::ai::generation::Metadata>,
    pub id: Option<i64>,
    pub expected_revision: Option<i64>,
    pub request_key: String,
    pub question: String,
    pub body: String,
    pub scope: Scope,
    pub citations: Vec<Selection>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedSource {
    pub state: ReferenceState,
    pub title: String,
    pub quote: String,
    pub text: Option<String>,
}

pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE knowledge_answers (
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

fn text(value: String, label: &str, max: usize) -> Result<String, String> {
    let value = value.trim().to_string();
    if value.is_empty() || value.chars().count() > max || value.contains('\0') {
        return Err(format!(
            "{label}不能为空，且不能超过 {max} 字符或包含空字符。"
        ));
    }
    Ok(value)
}

fn encode(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|_| "无法编码问答记录。".into())
}

fn canonical_text(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

fn normalize_scope(mut scope: Scope) -> Result<Scope, String> {
    if scope.product_ids.len() > 10 || scope.document_ids.len() > 100 {
        return Err("请选择 1–10 个产品，具体资料不能超过 100 份。".into());
    }
    scope.product_ids.sort_unstable();
    scope.product_ids.dedup();
    scope.document_ids.sort_unstable();
    scope.document_ids.dedup();
    if scope.product_ids.is_empty()
        || scope.product_ids.len() > 10
        || scope.document_ids.len() > 100
        || scope
            .product_ids
            .iter()
            .chain(&scope.document_ids)
            .any(|id| *id <= 0)
    {
        return Err("请选择 1–10 个产品，具体资料不能超过 100 份。".into());
    }
    Ok(scope)
}

fn document_in_scope(document: &super::KnowledgeSummary, scope: &Scope) -> bool {
    !document.deleted
        && !document.archived
        && document.status == "confirmed"
        && document.visibility == "public"
        && (scope.document_ids.is_empty() || scope.document_ids.contains(&document.id))
        && match document.product_id {
            Some(id) => scope.product_ids.contains(&id),
            None => scope.include_general,
        }
}

// The normal catalog reader includes internal notes. Answer preparation selects only
// the permitted fields and never decodes notes or other products' records.
fn answer_product(conn: &Connection, id: i64) -> Result<super::ProductRecord, String> {
    conn.query_row(
        "SELECT id,sku,name,unit,parameters_json,moq,lead_time_days,
         lead_time_note,archived,created_at,updated_at,lead_time_max_days,'' FROM products WHERE id=?1",
        [id], super::product_row,
    ).optional().map_err(db_error)?.ok_or_else(|| "产品不存在，请重新选择范围。".into())
}

fn validate_scope(conn: &Connection, scope: &Scope) -> Result<(), String> {
    for id in &scope.product_ids {
        if answer_product(conn, *id)?.archived {
            return Err("所选产品已归档，请重新选择范围。".into());
        }
    }
    for id in &scope.document_ids {
        if !document_in_scope(&read_summary(conn, *id)?, scope) {
            return Err(
                "所选资料已不可用或不属于当前产品范围，请选择已确认、对外可用的当前资料。".into(),
            );
        }
    }
    Ok(())
}

pub(crate) fn product_fields(product: &super::ProductRecord) -> Vec<(String, String, String)> {
    let mut fields = vec![
        ("sku".into(), "产品编号".into(), product.sku.clone()),
        ("name".into(), "产品名称".into(), product.name.clone()),
        ("unit".into(), "计量单位".into(), product.unit.clone()),
        (
            "moq".into(),
            "MOQ / 起订量".into(),
            product
                .moq
                .as_ref()
                .map(|v| format!("{v} {}", product.unit))
                .unwrap_or("未知".into()),
        ),
        (
            "leadTime".into(),
            "交期".into(),
            match product.lead_time_days {
                Some(days) => format!(
                    "{days}–{} 天；起算条件：{}",
                    product.lead_time_max_days.unwrap_or(days),
                    if product.lead_time_note.is_empty() {
                        "未说明"
                    } else {
                        &product.lead_time_note
                    }
                ),
                None => "未知".into(),
            },
        ),
    ];
    fields.extend(
        product
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                (
                    format!("parameter:{index}"),
                    parameter.name.clone(),
                    parameter.value.clone(),
                )
            }),
    );
    fields
}

fn product_source(
    product: &super::ProductRecord,
    field: String,
    label: &str,
    value: &str,
) -> Source {
    let reference = Reference::Product {
        product_id: product.id,
        field,
    };
    let text = canonical_text(&format!("{label}：{value}"));
    Source {
        fingerprint: digest(&format!("{}\n{text}", reference.key())),
        reference,
        title: format!("{}（{}）· {label}", product.name, product.sku),
        text,
        source: "产品档案字段".into(),
        conflict_note: String::new(),
        updated_at: product.updated_at.clone(),
    }
}

fn document_source(document: &super::KnowledgeSummary, page: super::KnowledgePage) -> Source {
    let text = canonical_text(&page.text);
    let reference = Reference::Document {
        document_id: document.id,
        version: document.version,
        page: page.page,
    };
    Source {
        fingerprint: digest(&format!("{}\n{}", reference.key(), text)),
        reference,
        title: format!(
            "{} · v{} · 第 {} 页",
            document.title, document.version, page.page
        ),
        text,
        source: document.source.clone(),
        conflict_note: document.conflict_note.clone(),
        updated_at: document.updated_at.clone(),
    }
}

fn terms(question: &str) -> Vec<String> {
    let lower = question.to_lowercase();
    let words = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut terms: BTreeSet<String> = words.collect();
    for word in lower.split(|ch| !('\u{4e00}'..='\u{9fff}').contains(&ch)) {
        let chinese: Vec<char> = word.chars().collect();
        if chinese.len() == 1 {
            terms.insert(word.to_string());
        }
        for pair in chinese.windows(2) {
            let term: String = pair.iter().collect();
            if ![
                "多少", "什么", "如何", "请问", "是否", "可以", "产品", "资料", "这个",
            ]
            .contains(&term.as_str())
            {
                terms.insert(term);
            }
        }
    }
    terms.into_iter().take(64).collect()
}

fn excerpt(raw: &str, terms: &[String]) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let lower = raw.to_lowercase();
    let first = terms
        .iter()
        .filter_map(|term| lower.find(term))
        .min()
        .and_then(|byte| {
            let mut lowered = 0;
            chars.iter().position(|ch| {
                lowered += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
                lowered > byte
            })
        })
        .unwrap_or(0);
    let start = first.saturating_sub(120);
    chars[start..(start + 600).min(chars.len())]
        .iter()
        .collect()
}

pub fn find_sources(dir: PathBuf, input: FindInput) -> Result<Findings, String> {
    let question = text(input.question, "问题或取材关键词", 500)?;
    let scope = normalize_scope(input.scope)?;
    let mut connection = open_catalog(dir)?;
    let conn = connection.transaction().map_err(db_error)?;
    validate_scope(&conn, &scope)?;
    let terms = terms(&question);
    let mut matches = Vec::new();
    let mut add = |mut source: Source| {
        let aliases = match &source.reference {
            Reference::Product { field, .. } => match field.as_str() {
                "sku" => "SKU 编号",
                "name" => "product name 名称",
                "unit" => "unit 单位",
                "moq" => "MOQ 起订量 最小订单量",
                "leadTime" => "交期 交货期 lead time",
                _ => "",
            },
            _ => "",
        };
        let searchable = format!("{} {} {aliases}", source.title, source.text).to_lowercase();
        let rank = terms
            .iter()
            .filter(|term| searchable.contains(term.as_str()))
            .count();
        if rank > 0 {
            source.text = excerpt(&source.text, &terms);
            matches.push((rank, source));
        }
    };
    for product_id in &scope.product_ids {
        let product = answer_product(&conn, *product_id)?;
        for (key, label, value) in product_fields(&product) {
            add(product_source(&product, key, &label, &value));
        }
    }
    for document in read_summaries(&conn, false)?
        .into_iter()
        .filter(|d| document_in_scope(d, &scope))
    {
        for page in read_pages(&conn, document.id, document.version)? {
            add(document_source(&document, page));
        }
    }
    matches.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.reference.key().cmp(&b.1.reference.key()))
    });
    let reached_limit = matches.len() > MAX_SOURCES;
    Ok(Findings {
        sources: matches
            .into_iter()
            .take(MAX_SOURCES)
            .map(|(_, source)| source)
            .collect(),
        reached_limit,
    })
}

/// Reads exactly the referenced field/page; deleted content is never returned.
fn inspect(
    conn: &Connection,
    reference: &Reference,
) -> Result<(ReferenceState, Option<Source>), String> {
    match reference {
        Reference::Product { product_id, field } => {
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM products WHERE id=?1)",
                    [product_id],
                    |r| r.get(0),
                )
                .map_err(db_error)?;
            if !exists {
                return Ok((ReferenceState::Missing, None));
            }
            let product = answer_product(conn, *product_id)?;
            let Some((key, label, value)) = product_fields(&product)
                .into_iter()
                .find(|(key, _, _)| key == field)
            else {
                return Ok((ReferenceState::Missing, None));
            };
            Ok((
                if product.archived {
                    ReferenceState::Archived
                } else {
                    ReferenceState::Current
                },
                Some(product_source(&product, key, &label, &value)),
            ))
        }
        Reference::Document {
            document_id,
            version,
            page,
        } => {
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM knowledge_documents WHERE id=?1)",
                    [document_id],
                    |r| r.get(0),
                )
                .map_err(db_error)?;
            if !exists {
                return Ok((ReferenceState::Missing, None));
            }
            let mut document = read_summary(conn, *document_id)?;
            if document.deleted {
                return Ok((ReferenceState::Deleted, None));
            }
            let state = if document.archived {
                ReferenceState::Archived
            } else if document.version != *version {
                ReferenceState::OldVersion
            } else {
                ReferenceState::Current
            };
            let raw: Option<String> = conn.query_row(
                "SELECT p.text FROM knowledge_content_pages p JOIN knowledge_versions v ON v.content_id=p.content_id
                 WHERE v.document_id=?1 AND v.version=?2 AND p.page=?3",
                params![document_id, version, page], |row| row.get(0),
            ).optional().map_err(db_error)?;
            let Some(raw) = raw else {
                return Ok((ReferenceState::Missing, None));
            };
            document.version = *version;
            Ok((
                state,
                Some(document_source(
                    &document,
                    super::KnowledgePage {
                        page: *page,
                        text: raw,
                    },
                )),
            ))
        }
    }
}

fn citation_state(conn: &Connection, citation: &Citation) -> Result<ReferenceState, String> {
    let (state, source) = inspect(conn, &citation.selection.reference)?;
    Ok(
        if state == ReferenceState::Current
            && source.is_some_and(|s| s.fingerprint != citation.selection.fingerprint)
        {
            ReferenceState::Changed
        } else {
            state
        },
    )
}

fn answer(conn: &Connection, id: i64) -> Result<Answer, String> {
    let (revision, data, created_at, updated_at): (i64, String, String, String) = conn
        .query_row(
            "SELECT revision,data,created_at,updated_at FROM knowledge_answers WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("问答记录不存在，请刷新。")?;
    let draft: Draft = serde_json::from_str(&data).map_err(|_| "问答记录无法读取。")?;
    let reference_states = draft
        .citations
        .iter()
        .map(|citation| citation_state(conn, citation))
        .collect::<Result<_, _>>()?;
    Ok(Answer {
        id,
        revision,
        draft,
        reference_states,
        created_at,
        updated_at,
    })
}

pub fn list_answers(dir: PathBuf) -> Result<Vec<Answer>, String> {
    let mut connection = open_catalog(dir)?;
    let conn = connection.transaction().map_err(db_error)?;
    let ids = conn
        .prepare("SELECT id FROM knowledge_answers ORDER BY updated_at DESC,id DESC")
        .map_err(db_error)?
        .query_map([], |r| r.get::<_, i64>(0))
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    ids.into_iter().map(|id| answer(&conn, id)).collect()
}

/// Revalidates the exact selected excerpts, not a new search or an entire document.
fn validate_selections(
    conn: &Connection,
    scope: &Scope,
    selections: Vec<Selection>,
) -> Result<Vec<Citation>, String> {
    if selections.is_empty() || selections.len() > 12 {
        return Err("请选择 1–12 个实际来源引用。".into());
    }
    let captured_at = chrono::Utc::now().to_rfc3339();
    let mut citations = Vec::new();
    let mut seen = BTreeSet::new();
    for mut selection in selections {
        selection.quote = text(canonical_text(&selection.quote), "引用原文", 1000)?;
        if !seen.insert(selection.reference.key()) {
            return Err("同一来源不能重复引用，请合并原文。".into());
        }
        let in_scope = match &selection.reference {
            Reference::Product { product_id, .. } => scope.product_ids.contains(product_id),
            Reference::Document { document_id, .. } => {
                document_in_scope(&read_summary(conn, *document_id)?, &scope)
            }
        };
        if !in_scope {
            return Err("引用不属于选定的产品与资料范围。".into());
        }
        let (state, source) = inspect(conn, &selection.reference)?;
        let source = source.ok_or("引用来源已不存在，请重新取材。")?;
        if state != ReferenceState::Current || source.fingerprint != selection.fingerprint {
            return Err("引用已更新或归档，请重新取材并核对草稿。".into());
        }
        if !source.text.contains(&selection.quote) {
            return Err("引用必须与实际来源原文一致；解释请写在答案正文。".into());
        }
        citations.push(Citation {
            selection,
            title: source.title,
            source: source.source,
            captured_at: captured_at.clone(),
            conflict_note: source.conflict_note,
        });
    }
    Ok(citations)
}

pub fn save_answer(dir: PathBuf, mut input: SaveInput) -> Result<Answer, String> {
    input.question = text(input.question, "问题", 500)?;
    input.body = text(input.body, "答案草稿", 12000)?;
    input.scope = normalize_scope(input.scope)?;
    if input.request_key.len() < 16
        || input.request_key.len() > 80
        || !input
            .request_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("保存标识无效，请重新打开草稿。".into());
    }
    if input.citations.is_empty() || input.citations.len() > 12 {
        return Err("请选择 1–12 个实际来源引用。".into());
    }
    for citation in &mut input.citations {
        citation.quote = text(canonical_text(&citation.quote), "引用原文", 1000)?;
    }
    let payload_hash = digest(&encode(&input)?);
    let mut conn = open_catalog(dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    if input.id.is_none() {
        let existing: Option<(i64, String)> = tx
            .query_row(
                "SELECT id,payload_hash FROM knowledge_answers WHERE request_key=?1",
                [&input.request_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        if let Some((id, old_hash)) = existing {
            if old_hash != payload_hash {
                return Err("此草稿已保存，请刷新记录后再编辑。".into());
            }
            return answer(&tx, id);
        }
    }
    validate_scope(&tx, &input.scope)?;
    let citations = validate_selections(&tx, &input.scope, input.citations)?;
    if let Some(metadata) = &input.generation {
        metadata.validate()?;
    }
    let data = encode(&Draft {
        generation: input.generation,
        origin: Origin::Manual,
        question: input.question,
        body: input.body,
        scope: input.scope,
        citations,
    })?;
    let (count, used): (i64, i64) = tx
        .query_row(
            "SELECT count(*),COALESCE(sum(length(CAST(data AS BLOB))),0) FROM knowledge_answers",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_error)?;
    let previous_size = if let Some(id) = input.id {
        tx.query_row(
            "SELECT length(CAST(data AS BLOB)) FROM knowledge_answers WHERE id=?1",
            [id],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("问答记录已删除，请刷新。")?
    } else {
        0
    };
    if (input.id.is_none() && count >= MAX_ANSWERS)
        || used - previous_size + data.len() as i64 > MAX_ANSWER_BYTES
    {
        return Err("问答记录达到 200 份或 5 MiB 上限，请先主动删除不需要的问答。".into());
    }
    let id = if let Some(id) = input.id {
        let changed = tx.execute("UPDATE knowledge_answers SET data=?1,payload_hash=?2,revision=revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?3 AND revision=?4", params![data,payload_hash,id,input.expected_revision]).map_err(db_error)?;
        if changed == 0 {
            return Err("问答已被修改，请刷新并保留当前草稿另行核对。".into());
        }
        id
    } else {
        tx.execute(
            "INSERT INTO knowledge_answers(request_key,payload_hash,data) VALUES(?1,?2,?3)",
            params![input.request_key, payload_hash, data],
        )
        .map_err(db_error)?;
        tx.last_insert_rowid()
    };
    let result = answer(&tx, id)?;
    tx.commit().map_err(db_error)?;
    Ok(result)
}

pub fn locate_source(dir: PathBuf, answer_id: i64, index: usize) -> Result<LocatedSource, String> {
    let mut connection = open_catalog(dir)?;
    let conn = connection.transaction().map_err(db_error)?;
    let saved = answer(&conn, answer_id)?;
    let citation = saved.draft.citations.get(index).ok_or("引用编号不存在。")?;
    let state = saved.reference_states[index];
    let (_, source) = inspect(&conn, &citation.selection.reference)?;
    Ok(LocatedSource {
        state,
        title: citation.title.clone(),
        quote: citation.selection.quote.clone(),
        text: source.map(|s| s.text),
    })
}

pub fn delete_answer(dir: PathBuf, id: i64) -> Result<(), String> {
    open_catalog(dir)?
        .execute("DELETE FROM knowledge_answers WHERE id=?1", [id])
        .map_err(db_error)?;
    Ok(())
}

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationInput {
    pub question: String,
    pub scope: Scope,
    pub citations: Vec<Selection>,
    pub expected_settings: crate::ai::AiSettings,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationContext {
    pub question: String,
    pub citations: Vec<Citation>,
}

pub fn prepare_generation(
    dir: PathBuf,
    input: GenerationInput,
) -> Result<GenerationContext, String> {
    let question = text(input.question, "问题", 500)?;
    let scope = normalize_scope(input.scope)?;
    let mut connection = open_catalog(dir)?;
    let tx = connection.transaction().map_err(db_error)?;
    validate_scope(&tx, &scope)?;
    let citations = validate_selections(&tx, &scope, input.citations)?;
    let context = GenerationContext {
        question,
        citations,
    };
    if encode(&context)?.len() > 24 * 1024 {
        return Err("问题及所选片段超过 24 KiB，请缩短引用后再生成。".into());
    }
    Ok(context)
}
