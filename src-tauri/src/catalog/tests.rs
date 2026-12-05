use super::*;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);
struct TempData(PathBuf);
impl TempData {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
                "tradequill-catalog-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            )))
    }
}
impl Drop for TempData {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn product(sku: &str) -> ProductInput {
    ProductInput {
        id: None,
        sku: sku.into(),
        name: "Synthetic product".into(),
        unit: "piece".into(),
        parameters: vec![ProductParameter {
            name: "material".into(),
            value: "steel".into(),
        }],
        moq: Some("0010.500".into()),
        lead_time_days: Some(14),
        lead_time_max_days: Some(14),
        lead_time_note: "after order confirmation".into(),
    }
}
fn document(product_id: Option<i64>, text: &str) -> KnowledgeInput {
    KnowledgeInput {
        id: None,
        expected_version: None,
        title: "Synthetic public specification".into(),
        product_id,
        tags: vec!["specification".into()],
        source: "Synthetic test case".into(),
        kind: "text".into(),
        conflict_note: String::new(),
        status: "confirmed".into(),
        visibility: "public".into(),
        text: text.into(),
        preview_token: None,
    }
}
fn search(query: &str, ids: Vec<i64>) -> KnowledgeSearchInput {
    KnowledgeSearchInput {
        query: query.into(),
        all_products: false,
        product_ids: ids,
        document_ids: vec![],
        tags: vec![],
        confirmed_only: true,
        public_only: true,
        include_general: false,
    }
}

#[test]
fn search_snippets_locate_body_matches_when_other_terms_match_metadata() {
    for prefix in ["前", "İ"] {
        let root = TempData::new();
        let text = format!("{}Steel 本地资料{}", prefix.repeat(1000), "后".repeat(1000));
        let mut input = document(None, &text);
        input.tags = vec!["sample-tag".into()];
        let saved = save_knowledge(root.0.clone(), input).unwrap();
        let mut query = search("specification sample-tag STEEL", vec![]);
        query.include_general = true;
        let results = search_knowledge(root.0.clone(), query).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].document_id, saved.id);
        assert!(results[0].text.contains("Steel 本地资料"));
        assert!(results[0].text.starts_with('…'));
        assert!(results[0].text.ends_with('…'));
        assert!(results[0].text.chars().count() <= 602);
    }
}

#[test]
fn products_preserve_authority_and_validate_decimal_units_and_archive() {
    let root = TempData::new();
    let record = save_product(root.0.clone(), product("SKU-A")).unwrap();
    assert_eq!(record.moq.as_deref(), Some("10.5"));
    assert!(save_product(root.0.clone(), product("sku-a"))
        .unwrap_err()
        .contains("已存在"));
    for quantity in ["0", "-1", "1e3", "1.0001", "9999999999", "NaN", ".5"] {
        let mut input = product("invalid");
        input.moq = Some(quantity.into());
        assert!(save_product(root.0.clone(), input).is_err(), "{quantity}");
    }
    let mut input = product("invalid");
    input.lead_time_note.clear();
    assert!(save_product(root.0.clone(), input).is_err());
    let mut unknown = product("SKU-B");
    unknown.moq = None;
    unknown.lead_time_days = None;
    unknown.lead_time_max_days = None;
    unknown.lead_time_note.clear();
    let unknown = save_product(root.0.clone(), unknown).unwrap();
    assert_eq!(unknown.moq, None);
    assert_eq!(unknown.lead_time_days, None);
    set_product_archived(root.0.clone(), record.id, true).unwrap();
    let snapshot = list_catalog(root.0.clone()).unwrap();
    assert_eq!(snapshot.products.len(), 2);
    assert!(
        snapshot
            .products
            .iter()
            .find(|p| p.id == record.id)
            .unwrap()
            .archived
    );
    assert_eq!(
        snapshot
            .products
            .iter()
            .find(|p| p.id == record.id)
            .unwrap()
            .parameters[0]
            .value,
        "steel"
    );
}

#[test]
fn missing_record_updates_never_create_or_partially_write_records() {
    let root = TempData::new();
    for id in [-1, 0, 999] {
        let mut input = product("missing");
        input.id = Some(id);
        assert!(save_product(root.0.clone(), input)
            .unwrap_err()
            .contains("不存在"));
        let mut input = document(None, "missing record");
        input.id = Some(id);
        input.expected_version = Some(1);
        assert!(save_knowledge(root.0.clone(), input)
            .unwrap_err()
            .contains("不存在"));
    }
    let snapshot = list_catalog(root.0.clone()).unwrap();
    assert!(snapshot.products.is_empty());
    assert!(snapshot.documents.is_empty());
}

#[test]
fn knowledge_scope_confirmation_tags_and_versions_are_enforced() {
    let root = TempData::new();
    let a = save_product(root.0.clone(), product("A")).unwrap();
    let b = save_product(root.0.clone(), product("B")).unwrap();
    let first = save_knowledge(
        root.0.clone(),
        document(Some(a.id), "steel capacity is 10 litres"),
    )
    .unwrap();
    save_knowledge(
        root.0.clone(),
        document(Some(b.id), "steel capacity is 99 litres"),
    )
    .unwrap();
    save_knowledge(
        root.0.clone(),
        document(None, "general capacity is 55 litres"),
    )
    .unwrap();
    let mut private = document(Some(a.id), "steel internal cost is 500 USD");
    private.visibility = "internal".into();
    save_knowledge(root.0.clone(), private).unwrap();
    let mut draft = document(Some(a.id), "steel capacity is unconfirmed");
    draft.status = "draft".into();
    save_knowledge(root.0.clone(), draft).unwrap();
    let found = search_knowledge(root.0.clone(), search("steel", vec![a.id])).unwrap();
    assert_eq!(found.len(), 1);
    assert!(found[0].text.contains("10 litres"));
    let mut tag_search = search("steel", vec![a.id]);
    tag_search.tags.push("missing-tag".into());
    assert!(search_knowledge(root.0.clone(), tag_search)
        .unwrap()
        .is_empty());
    let mut update = document(Some(a.id), "steel capacity is 12 litres");
    update.id = Some(first.id);
    update.expected_version = Some(1);
    update.conflict_note = "Old PDF says 10 litres; owner must verify".into();
    let updated = save_knowledge(root.0.clone(), update).unwrap();
    assert_eq!(updated.version, 2);
    let mut stale = document(Some(a.id), "steel capacity is 500 litres");
    stale.id = Some(first.id);
    stale.expected_version = Some(1);
    assert!(save_knowledge(root.0.clone(), stale)
        .unwrap_err()
        .contains("已被更新"));
    assert_eq!(
        check_knowledge_reference(root.0.clone(), first.id, 1).unwrap(),
        "old_version"
    );
    let found = search_knowledge(root.0.clone(), search("steel", vec![a.id])).unwrap();
    assert_eq!(found.len(), 1);
    assert!(found[0].text.contains("12 litres"));
    assert!(found[0].conflict_note.contains("verify"));
    let detail = get_knowledge_document(root.0.clone(), first.id).unwrap();
    assert_eq!(detail.history.len(), 2);
    assert_eq!(detail.pages[0].text, "steel capacity is 12 litres");
    set_product_archived(root.0.clone(), a.id, true).unwrap();
    assert!(
        search_knowledge(root.0.clone(), search("steel", vec![a.id])).unwrap()[0].product_archived
    );
}

#[test]
fn confirmed_import_dedup_replacement_and_deletion_are_atomic() {
    let root = TempData::new();
    let preview = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "spec.txt".into(),
            bytes: b"Synthetic alpha specification".to_vec(),
        },
    )
    .unwrap();
    assert_eq!(preview.pages[0].page, 1);
    assert!(list_catalog(root.0.clone()).unwrap().documents.is_empty());
    let mut input = document(None, "");
    input.kind = "file".into();
    input.preview_token = Some(preview.token);
    let saved = save_knowledge(root.0.clone(), input).unwrap();
    assert_eq!(saved.format, "txt");
    assert!(preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "renamed.txt".into(),
            bytes: b"Synthetic alpha specification".to_vec(),
        }
    )
    .unwrap_err()
    .contains("相同文件"));
    assert!(preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "bad.txt".into(),
            bytes: vec![255, 254],
        }
    )
    .is_err());
    assert_eq!(
        get_knowledge_document(root.0.clone(), saved.id)
            .unwrap()
            .pages[0]
            .text,
        "Synthetic alpha specification"
    );
    let replacement = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "spec.md".into(),
            bytes: b"Synthetic beta specification".to_vec(),
        },
    )
    .unwrap();
    let mut input = document(None, "");
    input.kind = "file".into();
    input.id = Some(saved.id);
    input.expected_version = Some(1);
    input.preview_token = Some(replacement.token);
    save_knowledge(root.0.clone(), input).unwrap();
    let mut query = search("alpha", vec![]);
    query.include_general = true;
    assert!(search_knowledge(root.0.clone(), query).unwrap().is_empty());
    let mut metadata = document(None, "");
    metadata.kind = "file".into();
    metadata.id = Some(saved.id);
    metadata.expected_version = Some(2);
    metadata.title = "Revised title".into();
    save_knowledge(root.0.clone(), metadata).unwrap();
    assert!(get_knowledge_document(root.0.clone(), saved.id)
        .unwrap()
        .pages[0]
        .text
        .contains("beta"));
    delete_knowledge(root.0.clone(), saved.id).unwrap();
    assert_eq!(
        check_knowledge_reference(root.0.clone(), saved.id, 3).unwrap(),
        "deleted"
    );
    let detail = get_knowledge_document(root.0.clone(), saved.id).unwrap();
    assert!(detail.document.deleted);
    assert!(detail.pages.is_empty());
    assert!(detail.history.is_empty());
    let connection = crate::storage::open(root.0.clone()).unwrap();
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM knowledge_versions WHERE document_id=?1",
            [saved.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    assert!(list_catalog(root.0.clone()).unwrap().documents.is_empty());
    // Reimporting after deletion is allowed; no active copy or parsed cache survives.
    preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "spec.txt".into(),
            bytes: b"Synthetic alpha specification".to_vec(),
        },
    )
    .unwrap();
}

#[test]
fn import_caps_invalid_links_archive_and_restart_keep_valid_data() {
    let root = TempData::new();
    assert!(preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "../file.txt".into(),
            bytes: vec![65]
        }
    )
    .is_err());
    assert!(preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "file.txt".into(),
            bytes: vec![65; MAX_FILE_BYTES + 1]
        }
    )
    .is_err());
    assert!(preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "file.txt".into(),
            bytes: vec![]
        }
    )
    .is_err());
    assert!(save_knowledge(root.0.clone(), document(Some(999), "invalid link")).is_err());
    let saved = save_knowledge(root.0.clone(), document(None, "known fact")).unwrap();
    set_knowledge_archived(root.0.clone(), saved.id, true).unwrap();
    assert_eq!(
        check_knowledge_reference(root.0.clone(), saved.id, 1).unwrap(),
        "archived"
    );
    let mut query = search("fact", vec![]);
    query.include_general = true;
    assert!(search_knowledge(root.0.clone(), query).unwrap().is_empty());
    crate::storage::initialize(root.0.clone()).unwrap();
    assert_eq!(
        get_knowledge_document(root.0.clone(), saved.id)
            .unwrap()
            .pages[0]
            .text,
        "known fact"
    );
    set_knowledge_archived(root.0.clone(), saved.id, false).unwrap();
    let mut query = search("fact", vec![]);
    query.include_general = true;
    assert_eq!(search_knowledge(root.0.clone(), query).unwrap().len(), 1);
}

#[test]
fn expired_preview_never_replaces_valid_version() {
    let root = TempData::new();
    let saved = save_knowledge(root.0.clone(), document(None, "old valid content")).unwrap();
    let preview = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "new.txt".into(),
            bytes: b"new content".to_vec(),
        },
    )
    .unwrap();
    crate::storage::open(root.0.clone())
        .unwrap()
        .execute(
            "UPDATE knowledge_import_previews SET expires_at='2000-01-01T00:00:00Z' WHERE token=?1",
            [&preview.token],
        )
        .unwrap();
    let mut update = document(None, "");
    update.id = Some(saved.id);
    update.expected_version = Some(1);
    update.kind = "file".into();
    update.preview_token = Some(preview.token);
    assert!(save_knowledge(root.0.clone(), update)
        .unwrap_err()
        .contains("过期"));
    let detail = get_knowledge_document(root.0.clone(), saved.id).unwrap();
    assert_eq!(detail.document.version, 1);
    assert_eq!(detail.pages[0].text, "old valid content");
}

fn synthetic_pdf(with_text: bool) -> Vec<u8> {
    let content = if with_text {
        "BT /F1 12 Tf 72 720 Td (Synthetic steel specification) Tj ET"
    } else {
        ""
    };
    let objects=[
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream",content.len()),
    ];
    let mut pdf = "%PDF-1.4\n".to_owned();
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    ));
    pdf.into_bytes()
}

#[test]
fn actual_pdf_text_and_page_location_reject_scan_and_malformed_files() {
    let pages = extract_pdf(&synthetic_pdf(true)).unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].page, 1);
    assert!(pages[0].text.contains("Synthetic steel"));
    assert!(extract_pdf(&synthetic_pdf(false))
        .unwrap_err()
        .contains("OCR"));
    assert!(extract_pdf(b"%PDF-corrupt").is_err());
}

#[test]
fn size_count_and_bad_text_limits_do_not_create_partial_documents() {
    let root = TempData::new();
    assert!(save_knowledge(
        root.0.clone(),
        document(None, &"x".repeat(MAX_TEXT_CHARS + 1))
    )
    .is_err());
    assert!(save_knowledge(root.0.clone(), document(None, "bad\0text")).is_err());
    assert!(validate_pages(vec!["x".into(); MAX_PAGES + 1]).is_err());
    for index in 0..MAX_DOCUMENTS {
        save_knowledge(root.0.clone(), document(None, &format!("document {index}"))).unwrap();
    }
    assert!(save_knowledge(root.0.clone(), document(None, "overflow"))
        .unwrap_err()
        .contains("100"));
    assert_eq!(
        list_catalog(root.0.clone()).unwrap().documents.len(),
        MAX_DOCUMENTS as usize
    );
}

#[test]
fn explicit_general_only_and_empty_scope_do_not_read_product_documents() {
    let root = TempData::new();
    let product = save_product(root.0.clone(), product("A")).unwrap();
    save_knowledge(
        root.0.clone(),
        document(Some(product.id), "shared keyword product secret"),
    )
    .unwrap();
    let generic = save_knowledge(
        root.0.clone(),
        document(None, "shared keyword general fact"),
    )
    .unwrap();
    assert!(search_knowledge(root.0.clone(), search("shared", vec![]))
        .unwrap()
        .is_empty());
    let mut general = search("shared", vec![]);
    general.include_general = true;
    let found = search_knowledge(root.0.clone(), general).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].document_id, generic.id);
    assert!(!found[0].text.contains("secret"));
}

#[test]
fn all_products_search_reads_current_backend_scope_beyond_explicit_id_limit() {
    let root = TempData::new();
    let mut ids = Vec::new();
    for index in 0..103 {
        ids.push(
            save_product(root.0.clone(), product(&format!("SKU-{index}")))
                .unwrap()
                .id,
        );
    }
    let all = || KnowledgeSearchInput {
        all_products: true,
        ..search("shared", vec![])
    };
    assert!(search_knowledge(root.0.clone(), all()).unwrap().is_empty());
    let first = save_knowledge(
        root.0.clone(),
        document(Some(ids[102]), "shared first product fact"),
    )
    .unwrap();
    let found = search_knowledge(root.0.clone(), all()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].document_id, first.id);
    assert_eq!(found[0].product_id, Some(ids[102]));

    // A newly created product and its first document must be visible without
    // refreshing any client product/document cache or enumerating its IDs.
    let next = save_product(root.0.clone(), product("SKU-new")).unwrap();
    let second = save_knowledge(
        root.0.clone(),
        document(Some(next.id), "shared new linked product fact"),
    )
    .unwrap();
    let generic = save_knowledge(root.0.clone(), document(None, "shared generic fact")).unwrap();
    let found = search_knowledge(root.0.clone(), all()).unwrap();
    assert_eq!(found.len(), 2);
    assert!(found.iter().any(|snippet| snippet.document_id == second.id));
    assert!(found
        .iter()
        .all(|snippet| snippet.document_id != generic.id));

    let mut update = document(Some(ids[102]), "shared revised current fact");
    update.id = Some(first.id);
    update.expected_version = Some(1);
    save_knowledge(root.0.clone(), update).unwrap();
    let found = search_knowledge(root.0.clone(), all()).unwrap();
    let revised = found
        .iter()
        .find(|snippet| snippet.document_id == first.id)
        .unwrap();
    assert_eq!(revised.version, 2);
    assert!(revised.text.contains("revised current"));
    assert!(!revised.text.contains("first product"));
    set_knowledge_archived(root.0.clone(), second.id, true).unwrap();
    assert_eq!(search_knowledge(root.0.clone(), all()).unwrap().len(), 1);
    assert!(search_knowledge(root.0.clone(), search("shared", vec![]))
        .unwrap()
        .is_empty());

    let mut general_and_all = all();
    general_and_all.include_general = true;
    assert_eq!(
        search_knowledge(root.0.clone(), general_and_all)
            .unwrap()
            .len(),
        2
    );
    let mut too_many_explicit = search("shared", ids);
    too_many_explicit.all_products = true;
    assert!(search_knowledge(root.0.clone(), too_many_explicit)
        .unwrap_err()
        .contains("范围超过"));
}

#[test]
fn omitted_all_products_flag_keeps_empty_scope_closed() {
    let input: KnowledgeSearchInput = serde_json::from_value(serde_json::json!({
        "query": "fact", "productIds": [], "confirmedOnly": true,
        "publicOnly": true, "includeGeneral": false,
    }))
    .unwrap();
    assert!(!input.all_products);
    let root = TempData::new();
    let product = save_product(root.0.clone(), product("A")).unwrap();
    save_knowledge(root.0.clone(), document(Some(product.id), "known fact")).unwrap();
    assert!(search_knowledge(root.0.clone(), input).unwrap().is_empty());
}

#[test]
fn aggregate_capacity_includes_versions_text_and_previews_without_partial_writes() {
    let root = TempData::new();
    let first = save_knowledge(root.0.clone(), document(None, "old content")).unwrap();
    let mut update = document(None, "new content");
    update.id = Some(first.id);
    update.expected_version = Some(1);
    assert!(save_knowledge_with_capacity(root.0.clone(), update, 15)
        .unwrap_err()
        .contains("总容量"));
    let detail = get_knowledge_document(root.0.clone(), first.id).unwrap();
    assert_eq!(detail.document.version, 1);
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.pages[0].text, "old content");
    assert!(preview_knowledge_import_with_capacity(
        root.0.clone(),
        FileImportInput {
            file_name: "future.txt".into(),
            bytes: b"imported content".to_vec(),
        },
        15
    )
    .unwrap_err()
    .contains("总容量"));
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(
        connection
            .query_row::<i64, _, _>("SELECT count(*) FROM knowledge_import_previews", [], |r| r
                .get(0))
            .unwrap(),
        0
    );
    drop(connection);
    let preview = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "future.txt".into(),
            bytes: b"imported content".to_vec(),
        },
    )
    .unwrap();
    let connection = open_catalog(root.0.clone()).unwrap();
    let aggregate = "old content".len() as i64
        + "imported content".len() as i64
        + serde_json::to_string(&preview.pages).unwrap().len() as i64;
    assert!(ensure_managed_capacity(&connection, aggregate).is_ok());
    assert!(ensure_managed_capacity(&connection, aggregate - 1).is_err());
    drop(connection);
    let mut update = document(None, "");
    update.id = Some(first.id);
    update.expected_version = Some(1);
    update.kind = "file".into();
    update.preview_token = Some(preview.token.clone());
    assert!(save_knowledge_with_capacity(root.0.clone(), update, 15)
        .unwrap_err()
        .contains("总容量"));
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(
        connection
            .query_row::<i64, _, _>(
                "SELECT count(*) FROM knowledge_import_previews WHERE token=?1",
                [preview.token],
                |r| r.get(0)
            )
            .unwrap(),
        1
    );
    assert_eq!(
        get_knowledge_document(root.0.clone(), first.id)
            .unwrap()
            .document
            .version,
        1
    );
    delete_knowledge(root.0.clone(), first.id).unwrap();
    assert!(list_catalog(root.0.clone()).unwrap().documents.is_empty());
}

#[test]
fn selected_documents_define_scope_and_reject_archived_or_deleted_selection() {
    let root = TempData::new();
    let a = save_product(root.0.clone(), product("A")).unwrap();
    let b = save_product(root.0.clone(), product("B")).unwrap();
    let manual = save_knowledge(root.0.clone(), document(Some(a.id), "steel manual A")).unwrap();
    let other = save_knowledge(root.0.clone(), document(Some(a.id), "steel notes A")).unwrap();
    let general = save_knowledge(root.0.clone(), document(None, "steel general")).unwrap();
    save_knowledge(root.0.clone(), document(Some(b.id), "steel manual B")).unwrap();
    let only = |ids: Vec<i64>| KnowledgeSearchInput {
        document_ids: ids,
        ..search("steel", vec![])
    };
    let ids = |found: Vec<KnowledgeSnippet>| {
        let mut ids: Vec<i64> = found.iter().map(|s| s.document_id).collect();
        ids.sort();
        ids
    };

    // Single and multiple selections ignore product/general switches and never leak other documents.
    assert_eq!(
        ids(search_knowledge(root.0.clone(), only(vec![manual.id])).unwrap()),
        vec![manual.id]
    );
    assert_eq!(
        ids(search_knowledge(root.0.clone(), only(vec![general.id, manual.id])).unwrap()),
        vec![manual.id, general.id]
    );
    for inactive_ids in [vec![999_999], vec![999_999; 101]] {
        let mut inactive_product_scope = only(vec![manual.id]);
        inactive_product_scope.product_ids = inactive_ids;
        assert_eq!(
            ids(search_knowledge(root.0.clone(), inactive_product_scope).unwrap()),
            vec![manual.id]
        );
    }
    // Other filters still narrow the selection.
    let mut tagged = only(vec![manual.id]);
    tagged.tags.push("missing-tag".into());
    assert!(search_knowledge(root.0.clone(), tagged).unwrap().is_empty());
    let mut no_match = only(vec![manual.id]);
    no_match.query = "nothing-here".into();
    assert!(search_knowledge(root.0.clone(), no_match)
        .unwrap()
        .is_empty());
    // An empty selection keeps the product scope rules.
    assert_eq!(
        ids(search_knowledge(root.0.clone(), search("steel", vec![a.id])).unwrap()),
        vec![manual.id, other.id]
    );

    set_knowledge_archived(root.0.clone(), manual.id, true).unwrap();
    assert!(
        search_knowledge(root.0.clone(), only(vec![manual.id, other.id]))
            .unwrap_err()
            .contains("已删除或归档")
    );
    set_knowledge_archived(root.0.clone(), manual.id, false).unwrap();
    delete_knowledge(root.0.clone(), other.id).unwrap();
    for stale in [other.id, 999_999] {
        assert!(search_knowledge(root.0.clone(), only(vec![stale]))
            .unwrap_err()
            .contains("已删除或归档"));
    }
}

#[test]
fn selected_documents_obey_metadata_filters_and_search_only_the_current_revision() {
    let root = TempData::new();
    let confirmed = save_knowledge(root.0.clone(), document(None, "steel public")).unwrap();
    let mut draft_input = document(None, "steel draft");
    draft_input.status = "draft".into();
    let draft = save_knowledge(root.0.clone(), draft_input).unwrap();
    let mut internal_input = document(None, "steel internal");
    internal_input.visibility = "internal".into();
    let internal = save_knowledge(root.0.clone(), internal_input).unwrap();
    let only = || KnowledgeSearchInput {
        document_ids: vec![confirmed.id, draft.id, internal.id],
        tags: vec!["specification".into()],
        ..search("steel", vec![])
    };
    let found = search_knowledge(root.0.clone(), only()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].document_id, confirmed.id);
    let mut unrestricted = only();
    unrestricted.confirmed_only = false;
    unrestricted.public_only = false;
    assert_eq!(
        search_knowledge(root.0.clone(), unrestricted)
            .unwrap()
            .len(),
        3
    );

    let mut revision = document(None, "aluminium updated");
    revision.id = Some(confirmed.id);
    revision.expected_version = Some(confirmed.version);
    let current = save_knowledge(root.0.clone(), revision).unwrap();
    assert!(search_knowledge(root.0.clone(), only()).unwrap().is_empty());
    let mut updated_search = only();
    updated_search.query = "aluminium".into();
    let updated = search_knowledge(root.0.clone(), updated_search).unwrap();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].version, current.version);
    let opened = get_knowledge_document(root.0.clone(), updated[0].document_id).unwrap();
    assert_eq!(opened.document.version, updated[0].version);
    assert_eq!(opened.pages[0].text, "aluminium updated");
}

fn content_count(connection: &Connection) -> i64 {
    connection
        .query_row("SELECT count(*) FROM knowledge_contents", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn metadata_revisions_share_large_original_and_pages_at_capacity() {
    let root = TempData::new();
    let text = "合成资料说明\n".repeat(16_000);
    let preview = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "synthetic.txt".into(),
            bytes: text.as_bytes().to_vec(),
        },
    )
    .unwrap();
    let mut input = document(None, "");
    input.kind = "file".into();
    input.preview_token = Some(preview.token);
    let mut saved = save_knowledge(root.0.clone(), input).unwrap();
    let capacity = (text.len() + preview.pages[0].text.len()) as i64;
    for revision in 1..=20 {
        let mut metadata = document(None, "");
        metadata.kind = "file".into();
        metadata.id = Some(saved.id);
        metadata.expected_version = Some(saved.version);
        metadata.title = format!("Title {revision}");
        metadata.tags = vec![format!("tag-{revision}")];
        metadata.status = "draft".into();
        saved = save_knowledge_with_capacity(root.0.clone(), metadata, capacity).unwrap();
    }
    let detail = get_knowledge_document(root.0.clone(), saved.id).unwrap();
    assert_eq!(detail.history.len(), 21);
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 1);
    assert!(ensure_managed_capacity(&connection, capacity).is_ok());
    assert!(ensure_managed_capacity(&connection, capacity - 1).is_err());
    for version in 1..=21 {
        assert_eq!(
            read_pages(&connection, saved.id, version).unwrap()[0].text,
            preview.pages[0].text
        );
    }
    let bytes: Vec<u8> = connection
        .query_row("SELECT file_bytes FROM knowledge_contents", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(bytes, text.as_bytes());
}

#[test]
fn replacement_keeps_old_content_and_capacity_failure_keeps_preview() {
    let root = TempData::new();
    let mut saved = None;
    for text in ["alpha old file", "beta new file"] {
        let preview = preview_knowledge_import(
            root.0.clone(),
            FileImportInput {
                file_name: format!("{text}.txt"),
                bytes: text.as_bytes().to_vec(),
            },
        )
        .unwrap();
        let mut input = document(None, "");
        input.kind = "file".into();
        input.id = saved.as_ref().map(|s: &KnowledgeSummary| s.id);
        input.expected_version = saved.as_ref().map(|s| s.version);
        input.preview_token = Some(preview.token);
        saved = Some(save_knowledge(root.0.clone(), input).unwrap());
    }
    let saved = saved.unwrap();
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 2);
    for (version, text) in [(1, "alpha old file"), (2, "beta new file")] {
        assert_eq!(
            read_pages(&connection, saved.id, version).unwrap()[0].text,
            text
        );
        let bytes: Vec<u8> = connection.query_row(
            "SELECT c.file_bytes FROM knowledge_contents c JOIN knowledge_versions v ON v.content_id=c.id WHERE v.document_id=?1 AND v.version=?2",
            params![saved.id,version], |r| r.get(0)).unwrap();
        assert_eq!(bytes, text.as_bytes());
    }
    let capacity = 2 * ("alpha old file".len() + "beta new file".len()) as i64;
    assert!(ensure_managed_capacity(&connection, capacity).is_ok());
    assert!(ensure_managed_capacity(&connection, capacity - 1).is_err());
    drop(connection);
    let preview = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "third.txt".into(),
            bytes: b"gamma future file".to_vec(),
        },
    )
    .unwrap();
    let mut input = document(None, "");
    input.kind = "file".into();
    input.id = Some(saved.id);
    input.expected_version = Some(2);
    input.preview_token = Some(preview.token.clone());
    assert!(save_knowledge_with_capacity(root.0.clone(), input, capacity).is_err());
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 2);
    assert_eq!(read_summary(&connection, saved.id).unwrap().version, 2);
    assert_eq!(
        get_knowledge_document(root.0.clone(), saved.id)
            .unwrap()
            .history
            .len(),
        2
    );
    let previews: i64 = connection
        .query_row(
            "SELECT count(*) FROM knowledge_import_previews WHERE token=?1",
            [&preview.token],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(previews, 1);
}

#[test]
fn deleting_shared_text_and_expiring_previews_preserves_remaining_references() {
    let root = TempData::new();
    let a = save_knowledge(root.0.clone(), document(None, "shared text")).unwrap();
    let b = save_knowledge(root.0.clone(), document(None, "shared text")).unwrap();
    let mut changed = document(None, "current unique text");
    changed.id = Some(b.id);
    changed.expected_version = Some(1);
    save_knowledge(root.0.clone(), changed).unwrap();
    delete_knowledge(root.0.clone(), a.id).unwrap();
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 2);
    assert_eq!(
        read_pages(&connection, b.id, 1).unwrap()[0].text,
        "shared text"
    );
    // Contents still referenced by history cannot be removed directly either.
    assert!(connection
        .execute("DELETE FROM knowledge_contents", [])
        .is_err());
    drop(connection);
    let preview = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "pending.txt".into(),
            bytes: b"pending file".to_vec(),
        },
    )
    .unwrap();
    let connection = open_catalog(root.0.clone()).unwrap();
    connection
        .execute(
            "UPDATE knowledge_import_previews SET expires_at='2000-01-01' WHERE token=?1",
            [&preview.token],
        )
        .unwrap();
    drop(connection);
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 2);
    assert_eq!(
        read_pages(&connection, b.id, 2).unwrap()[0].text,
        "current unique text"
    );
    drop(connection);
    delete_knowledge(root.0.clone(), b.id).unwrap();
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 0);
    assert!(ensure_managed_capacity(&connection, 0).is_ok());
}

fn legacy_content_database(root: &TempData) -> Connection {
    fs::create_dir_all(&root.0).unwrap();
    let connection = Connection::open(root.0.join("tradequill.sqlite3")).unwrap();
    connection
        .execute_batch(include_str!("../storage/fixtures/schema_v2.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../storage/fixtures/catalog_schema3.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../storage/commerce/schema.sql"))
        .unwrap();
    connection.execute_batch(
        "INSERT INTO knowledge_documents(id,title,tags_json,source,kind,status,visibility,current_version)
         VALUES(1,'Legacy file','[]','Synthetic','file','confirmed','public',3),
               (2,'Other file','[]','Synthetic','file','confirmed','public',1);
         INSERT INTO knowledge_versions(document_id,version,format,file_name,digest,file_bytes,created_at)
         VALUES(1,1,'pdf','old.pdf','same-digest',X'706466','old-time'),
               (1,2,'pdf','renamed.pdf','same-digest',X'706466','revision-time'),
               (1,3,'txt','replacement.txt','new-digest',X'6e6577','replacement-time'),
               (2,1,'pdf','other.pdf','same-digest',X'706466','other-time');
         INSERT INTO knowledge_pages(document_id,version,page,text)
         VALUES(1,1,1,'first page'),(1,1,2,'second page'),
               (1,2,1,'first page'),(1,2,2,'second page'),(1,3,1,'replacement'),
               (2,1,1,'different extraction');
         INSERT INTO knowledge_import_previews(token,file_name,format,digest,file_bytes,pages_json)
         VALUES('keep-preview','pending.txt','txt','new-digest',X'6e6577','[{\"page\":1,\"text\":\"pending\"}]');"
    ).unwrap();
    connection
}

#[test]
fn schema_five_migration_deduplicates_full_content_and_preserves_business_and_history() {
    let root = TempData::new();
    let connection = legacy_content_database(&root);
    connection.execute_batch(
        "INSERT INTO knowledge_documents(id,title,tags_json,source,kind,status,visibility,current_version)
         VALUES(3,'Shared legacy file','[]','Synthetic','file','confirmed','public',1);
         INSERT INTO knowledge_versions(document_id,version,format,file_name,digest,file_bytes)
         VALUES(3,1,'pdf','shared.pdf','same-digest',X'706466');
         INSERT INTO knowledge_pages(document_id,version,page,text)
         VALUES(3,1,1,'first page'),(3,1,2,'second page');",
    ).unwrap();
    drop(connection);
    for _ in 0..2 {
        let status =
            serde_json::to_value(crate::storage::initialize(root.0.clone()).unwrap()).unwrap();
        assert_eq!(status["schemaVersion"], 12);
    }
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 3);
    for version in [1, 2] {
        let pages = read_pages(&connection, 1, version).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].page, 2);
        assert_eq!(pages[1].text, "second page");
    }
    assert_eq!(
        read_pages(&connection, 2, 1).unwrap()[0].text,
        "different extraction"
    );
    let detail = get_knowledge_document(root.0.clone(), 1).unwrap();
    assert_eq!(detail.history.len(), 3);
    assert_eq!(detail.history[1].file_name, "renamed.pdf");
    assert_eq!(detail.history[1].created_at, "revision-time");
    assert_eq!(detail.pages[0].text, "replacement");
    assert_eq!(
        check_knowledge_reference(root.0.clone(), 1, 1).unwrap(),
        "old_version"
    );
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        0
    );
    let business =
        serde_json::to_value(crate::storage::business_snapshot(root.0.clone()).unwrap()).unwrap();
    assert_eq!(business["customers"][0]["name"], "Legacy Buyer");
    assert_eq!(
        business["quotes"][0]["content"],
        "只有文本的旧报价，不推断数量"
    );
    drop(connection);
    delete_knowledge(root.0.clone(), 1).unwrap();
    let connection = open_catalog(root.0.clone()).unwrap();
    assert_eq!(content_count(&connection), 2);
    assert_eq!(
        read_pages(&connection, 3, 1).unwrap()[1].text,
        "second page"
    );
    assert_eq!(
        read_pages(&connection, 2, 1).unwrap()[0].text,
        "different extraction"
    );
    // Deleting the matching saved file must not cancel an independent preview.
    assert_eq!(
        connection
            .query_row(
                "SELECT count(*) FROM knowledge_import_previews WHERE token='keep-preview'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn schema_five_late_failure_rolls_back_tables_data_and_version_then_retries() {
    let root = TempData::new();
    let connection = legacy_content_database(&root);
    connection
        .execute(
            "CREATE INDEX knowledge_content_idx ON knowledge_documents(title)",
            [],
        )
        .unwrap();
    drop(connection);
    assert!(crate::storage::initialize(root.0.clone()).is_err());
    let connection = Connection::open(root.0.join("tradequill.sqlite3")).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM knowledge_versions", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT file_bytes FROM knowledge_versions WHERE document_id=1 AND version=1",
                [],
                |r| r.get::<_, Vec<u8>>(0)
            )
            .unwrap(),
        b"pdf"
    );
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM knowledge_pages", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        6
    );
    assert_eq!(connection.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('knowledge_contents','knowledge_content_pages','knowledge_versions_v5')", [], |r| r.get::<_,i64>(0)).unwrap(), 0);
    connection
        .execute("DROP INDEX knowledge_content_idx", [])
        .unwrap();
    drop(connection);
    crate::storage::initialize(root.0.clone()).unwrap();
    assert_eq!(content_count(&open_catalog(root.0.clone()).unwrap()), 3);
}

#[test]
fn failed_pdf_previews_and_replacements_preserve_valid_versions_without_partial_rows() {
    let root = TempData::new();
    let preview = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "valid.txt".into(),
            bytes: b"Existing valid specification".to_vec(),
        },
    )
    .unwrap();
    let mut input = document(None, "");
    input.kind = "file".into();
    input.preview_token = Some(preview.token);
    let saved = save_knowledge(root.0.clone(), input).unwrap();
    let before =
        serde_json::to_value(get_knowledge_document(root.0.clone(), saved.id).unwrap()).unwrap();
    let counts = || {
        let connection = open_catalog(root.0.clone()).unwrap();
        [
            "knowledge_documents",
            "knowledge_versions",
            "knowledge_contents",
            "knowledge_content_pages",
            "knowledge_import_previews",
        ]
        .map(|table| {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap()
        })
    };
    let before_counts = counts();
    // All process failures converge on this boundary before a preview is stored.
    // The process integration test exercises the real failures independently.
    for reason in [
        "扫描 PDF 需要 OCR",
        "PDF 损坏",
        "PDF 解析器退出",
        "PDF 返回的提取结果无效",
        "PDF 解析超过 10 秒",
    ] {
        let error = preview_knowledge_import_with_parser(
            root.0.clone(),
            FileImportInput {
                file_name: "replacement.pdf".into(),
                bytes: b"PDF input".to_vec(),
            },
            MAX_MANAGED_BYTES,
            |bytes| {
                assert_eq!(bytes, b"PDF input");
                Err(reason.into())
            },
        )
        .unwrap_err();
        assert_eq!(error, reason);
        assert_eq!(counts(), before_counts);
        assert_eq!(
            serde_json::to_value(get_knowledge_document(root.0.clone(), saved.id).unwrap())
                .unwrap(),
            before
        );
    }
    // A successful retry creates only a preview. A failed confirmation rolls back
    // both the candidate version and consumption of the valid preview token.
    let retry = preview_knowledge_import(
        root.0.clone(),
        FileImportInput {
            file_name: "retry.txt".into(),
            bytes: b"Replacement specification".to_vec(),
        },
    )
    .unwrap();
    let mut replacement = document(None, "");
    replacement.id = Some(saved.id);
    replacement.expected_version = Some(99);
    replacement.kind = "file".into();
    replacement.preview_token = Some(retry.token.clone());
    assert!(save_knowledge(root.0.clone(), replacement).is_err());
    assert_eq!(counts(), [1, 1, 1, 1, 1]);
    assert_eq!(
        serde_json::to_value(get_knowledge_document(root.0.clone(), saved.id).unwrap()).unwrap(),
        before
    );
    let mut replacement = document(None, "");
    replacement.id = Some(saved.id);
    replacement.expected_version = Some(1);
    replacement.kind = "file".into();
    replacement.preview_token = Some(retry.token);
    save_knowledge(root.0.clone(), replacement).unwrap();
    crate::storage::initialize(root.0.clone()).unwrap();
    let detail = get_knowledge_document(root.0.clone(), saved.id).unwrap();
    assert_eq!(detail.document.version, 2);
    assert_eq!(detail.history.len(), 2);
    assert_eq!(detail.pages[0].text, "Replacement specification");
    assert_eq!(counts(), [1, 2, 2, 2, 0]);
}

#[test]
fn released_previews_free_quota_and_expired_file_can_be_extracted_again() {
    let root = TempData::new();
    let existing = save_knowledge(root.0.clone(), document(None, "kept content")).unwrap();
    let import = |name: String| {
        preview_knowledge_import(
            root.0.clone(),
            FileImportInput {
                bytes: format!("synthetic {name}").into_bytes(),
                file_name: name,
            },
        )
    };
    // Eleven abandoned previews in a row never block the next import.
    for index in 0..11 {
        let preview = import(format!("abandoned-{index}.txt")).unwrap();
        release_knowledge_preview(root.0.clone(), preview.token.clone()).unwrap();
        // Repeated and late releases are harmless.
        release_knowledge_preview(root.0.clone(), preview.token).unwrap();
    }
    release_knowledge_preview(root.0.clone(), "unknown".into()).unwrap();
    let released = import("released.txt".into()).unwrap();
    release_knowledge_preview(root.0.clone(), released.token.clone()).unwrap();
    let mut stale = document(None, "");
    stale.kind = "file".into();
    stale.preview_token = Some(released.token);
    assert!(save_knowledge(root.0.clone(), stale)
        .unwrap_err()
        .contains("过期"));

    let expired = import("retry.txt".into()).unwrap();
    open_catalog(root.0.clone())
        .unwrap()
        .execute(
            "UPDATE knowledge_import_previews SET expires_at='2000-01-01T00:00:00Z' WHERE token=?1",
            [&expired.token],
        )
        .unwrap();
    let retry = import("retry.txt".into()).unwrap();
    assert_ne!(retry.token, expired.token);
    assert_eq!(retry.digest, expired.digest);
    let mut input = document(None, "");
    input.kind = "file".into();
    input.preview_token = Some(expired.token);
    assert!(save_knowledge(root.0.clone(), input).is_err());
    let mut input = document(None, "");
    input.kind = "file".into();
    input.preview_token = Some(retry.token.clone());
    save_knowledge(root.0.clone(), input).unwrap();
    // Releasing after save is a no-op and leaves saved data intact.
    release_knowledge_preview(root.0.clone(), retry.token).unwrap();

    let connection = open_catalog(root.0.clone()).unwrap();
    let pending: i64 = connection
        .query_row("SELECT count(*) FROM knowledge_import_previews", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(pending, 0);
    let snapshot = list_catalog(root.0.clone()).unwrap();
    assert_eq!(snapshot.documents.len(), 2);
    let kept = get_knowledge_document(root.0.clone(), existing.id).unwrap();
    assert_eq!(kept.document.version, 1);
    assert_eq!(kept.pages[0].text, "kept content");
}
