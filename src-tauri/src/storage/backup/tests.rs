use super::*;

fn legacy_schema_data(version: i64) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let db = configured_connection(&root.path().join(DATABASE)).unwrap();
    db.execute_batch(include_str!("../fixtures/schema2.sql"))
        .unwrap();
    if version >= 3 {
        db.execute_batch(include_str!("../fixtures/catalog_schema3.sql"))
            .unwrap();
    }
    if version >= 4 {
        db.execute_batch(include_str!("../commerce/schema.sql"))
            .unwrap();
    }
    db.execute(
        "INSERT INTO customers(id,name,company,email,phone,country,source,notes)
         VALUES(1,'Synthetic buyer','Example Ltd','','','US','test','')",
        [],
    )
    .unwrap();
    root
}

/// Genuine pre-content-reuse layout, shared with the restore compatibility tests.
pub(in crate::storage) fn legacy_schema_four_data() -> tempfile::TempDir {
    let root = legacy_schema_data(4);
    let db = configured_connection(&root.path().join(DATABASE)).unwrap();
    db.execute_batch(
        "INSERT INTO knowledge_documents(id,title,tags_json,source,kind,status,visibility,current_version)
         VALUES(1,'Synthetic manual','[]','test','file','confirmed','private',3);",
    ).unwrap();
    for version in 1..=3 {
        let bytes = synthetic_pdf(version.min(2));
        let file_name = if version == 3 {
            "manual-v2-revised.pdf".into()
        } else {
            format!("manual-v{version}.pdf")
        };
        db.execute(
            "INSERT INTO knowledge_versions(document_id,version,format,file_name,digest,file_bytes,created_at)
             VALUES(1,?1,'pdf',?2,?3,?4,?5)",
            rusqlite::params![version, file_name, format!("{:x}", Sha256::digest(&bytes)),
                bytes, format!("2026-11-29T08:00:0{version}.000Z")],
        )
        .unwrap();
    }
    db.execute_batch(
        "INSERT INTO knowledge_pages(document_id,version,page,text)
         VALUES(1,1,1,'Version one'),(1,2,1,'Version two'),(1,2,2,'Second page'),
               (1,3,1,'Version two'),(1,3,2,'Second page');",
    )
    .unwrap();
    root
}

/// Apply the historical 4→5 migration without opening through today's initializer.
/// content.rs is byte-identical to schema 5 integration 55e95e5 (blob 0261c960).
pub(in crate::storage) fn legacy_schema_five_data() -> tempfile::TempDir {
    let root = legacy_schema_four_data();
    let mut db = configured_connection(&root.path().join(DATABASE)).unwrap();
    let transaction = db.transaction().unwrap();
    crate::catalog::content::migrate(&transaction).unwrap();
    transaction.pragma_update(None, "user_version", 5).unwrap();
    transaction.commit().unwrap();
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        5
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='knowledge_answers'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row(
            "SELECT value FROM app_metadata WHERE key='product'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "TradeQuill"
    );
    root
}

pub(in crate::storage) fn synthetic_data() -> tempfile::TempDir {
    let root = legacy_schema_four_data();
    super::super::initialize_database(root.path()).unwrap();
    use crate::storage::commerce::*;
    let product = Product {
        code: "SYN-01".into(),
        name: "Synthetic sample".into(),
        parameters: vec![],
        unit: "piece".into(),
        moq: None,
        lead_days_min: None,
        lead_days_max: None,
        lead_time_note: String::new(),
        notes: String::new(),
        archived: false,
    };
    let product_id = save_product(
        root.path().into(),
        Input {
            id: None,
            data: product.clone(),
        },
    )
    .unwrap();
    let quote_id = save_structured_quote(
        root.path().into(),
        StructuredQuoteInput {
            request_key: "synthetic-quote".into(),
            previous_quote_id: None,
            fields: QuoteFields {
                customer_id: 1,
                inquiry_id: None,
                quoted_on: "2026-11-29".into(),
                valid_until: "2026-12-29".into(),
                seller: "Synthetic seller".into(),
                terms: "FOB".into(),
                currency: "USD".into(),
                discount: "0".into(),
                tax: "0".into(),
                freight: "0".into(),
                lines: vec![QuoteLine {
                    product_id,
                    product,
                    quantity: "1".into(),
                    unit_price: "15.00".into(),
                }],
            },
        },
    )
    .unwrap();
    let order_id = create_order(root.path().into(), quote_id, "2026-11-29".into()).unwrap();
    save_order_costs(
        root.path().into(),
        CostsInput {
            order_id,
            expected_version: 1,
            entries: vec![CostEntry {
                category: "purchase".into(),
                amount: "12.50".into(),
                currency: "USD".into(),
                occurred_on: "2026-11-29".into(),
                notes: "Synthetic cost".into(),
                supplier_id: None,
                supplier_name: String::new(),
                product_id: None,
                offer_id: None,
                rate: None,
                rate_on: None,
                confirmed: true,
            }],
            complete: true,
            completeness_note: "Synthetic full cost".into(),
            reason: "Fixture".into(),
        },
    )
    .unwrap();
    use crate::catalog::answers::{self, FindInput, Reference, SaveInput, Scope, Selection};
    let scope = Scope {
        product_ids: vec![product_id],
        ..Scope::default()
    };
    let source = answers::find_sources(
        root.path().into(),
        FindInput {
            question: "SYN-01".into(),
            scope: scope.clone(),
        },
    )
    .unwrap()
    .sources
    .into_iter()
    .find(|source| matches!(&source.reference, Reference::Product { field, .. } if field == "sku"))
    .unwrap();
    answers::save_answer(
        root.path().into(),
        SaveInput {
            generation: Some(crate::ai::generation::Metadata {
                provider: crate::ai::Provider::OpenaiCompatible,
                model: "synthetic-backup-model".into(),
                reported_model: None,
                endpoint: "http://localhost:1234/v1".into(),
                generated_at: "2026-12-01T00:00:00Z".into(),
                input_tokens: Some(10),
                output_tokens: Some(20),
            }),
            id: None,
            expected_revision: None,
            request_key: "synthetic-backup-answer-0001".into(),
            question: "What is the product code?".into(),
            body: "Manual fixture answer: product code SYN-01.".into(),
            scope,
            citations: vec![Selection {
                reference: source.reference,
                fingerprint: source.fingerprint,
                quote: source.text,
            }],
        },
    )
    .unwrap();
    let db = configured_connection(&root.path().join(DATABASE)).unwrap();
    // Seed residue after migration so the snapshot, rather than migration, must remove it.
    db.execute_batch(
        "INSERT INTO knowledge_import_previews(token,file_name,format,digest,file_bytes,pages_json)
         VALUES('preview','pending.pdf','pdf','fixture',X'50454E44494E472D534543524554','[]');
         PRAGMA secure_delete=OFF;
         CREATE TABLE deleted_content(data BLOB);
         INSERT INTO deleted_content(data) VALUES(CAST('DELETED-CONTENT-MUST-NOT-SURVIVE' AS BLOB));
         DELETE FROM deleted_content;",
    )
    .unwrap();
    drop(db);
    fs::create_dir_all(root.path().join(ATTACHMENTS).join("nested")).unwrap();
    fs::write(
        root.path().join(ATTACHMENTS).join("nested/sample.bin"),
        [0, 1, 2, 255],
    )
    .unwrap();
    root
}

fn assert_knowledge_history(db: &Connection) {
    let bytes: Vec<Vec<u8>> = db
        .prepare("SELECT c.file_bytes FROM knowledge_versions v JOIN knowledge_contents c ON c.id=v.content_id ORDER BY v.version")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        bytes,
        vec![synthetic_pdf(1), synthetic_pdf(2), synthetic_pdf(2)]
    );
    let content_ids: Vec<i64> = db
        .prepare("SELECT content_id FROM knowledge_versions ORDER BY version")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(content_ids.len(), 3);
    assert_ne!(content_ids[0], content_ids[1]);
    assert_eq!(content_ids[1], content_ids[2]);
    assert_eq!(
        db.query_row("SELECT count(*) FROM knowledge_contents", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    let pages: Vec<(i64, i64, String)> = db
        .prepare("SELECT v.version,p.page,p.text FROM knowledge_versions v JOIN knowledge_content_pages p ON p.content_id=v.content_id ORDER BY v.version,p.page")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        pages,
        vec![
            (1, 1, "Version one".into()),
            (2, 1, "Version two".into()),
            (2, 2, "Second page".into()),
            (3, 1, "Version two".into()),
            (3, 2, "Second page".into()),
        ]
    );
    let metadata: Vec<(i64, String, String)> = db
        .prepare("SELECT version,file_name,created_at FROM knowledge_versions ORDER BY version")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        metadata,
        vec![
            (1, "manual-v1.pdf".into(), "2026-11-29T08:00:01.000Z".into()),
            (2, "manual-v2.pdf".into(), "2026-11-29T08:00:02.000Z".into()),
            (
                3,
                "manual-v2-revised.pdf".into(),
                "2026-11-29T08:00:03.000Z".into()
            ),
        ]
    );
    assert_eq!(
        db.query_row(
            "SELECT current_version FROM knowledge_documents WHERE id=1",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        3
    );
}

#[test]
fn creates_a_complete_compact_snapshot_without_mutating_live_data() {
    let _serial = crate::storage::tests::gate_serial();
    let data = synthetic_data();
    let expected_answers = crate::catalog::answers::list_answers(data.path().into()).unwrap();
    assert_eq!(
        expected_answers.len(),
        1,
        "the full backup fixture must contain a saved manual answer"
    );
    assert_eq!(expected_answers[0].revision, 1);
    assert_eq!(
        expected_answers[0].draft.body,
        "Manual fixture answer: product code SYN-01."
    );
    assert_eq!(
        expected_answers[0].draft.citations[0].selection.quote,
        "产品编号：SYN-01"
    );
    assert_eq!(
        expected_answers[0].reference_states,
        vec![crate::catalog::answers::ReferenceState::Current]
    );
    assert!(matches!(
        expected_answers[0].draft.origin,
        crate::catalog::answers::Origin::Manual
    ));
    let expected_answers = serde_json::to_value(expected_answers).unwrap();
    let output = tempfile::tempdir().unwrap();
    let target = output.path().join("complete.tqbackup");
    let original = fs::read(data.path().join(DATABASE)).unwrap();
    for marker in [
        b"PENDING-SECRET".as_slice(),
        b"DELETED-CONTENT-MUST-NOT-SURVIVE".as_slice(),
    ] {
        assert!(original.windows(marker.len()).any(|bytes| bytes == marker));
    }
    let result = create_backup(data.path(), &target).unwrap();
    let manifest = verify_backup(data.path(), &target).unwrap();
    assert_eq!(result.file_name, "complete.tqbackup");
    assert_eq!(
        manifest.counts,
        Counts {
            customers: 1,
            orders: 1,
            knowledge_documents: 1
        }
    );
    assert_eq!(fs::read(data.path().join(DATABASE)).unwrap(), original);
    let restored = data.path().join(".restore-staging/extracted");
    verify_and_extract(data.path(), &target, &restored).unwrap();
    let db = Connection::open(restored.join(DATABASE)).unwrap();
    assert_eq!(manifest.schema_version, SCHEMA_VERSION);
    assert_knowledge_history(&db);
    assert_eq!(
        serde_json::to_value(crate::catalog::answers::list_answers(restored.clone()).unwrap())
            .unwrap(),
        expected_answers
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM knowledge_import_previews", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap(),
        0
    );
    let order_json: String = db
        .query_row("SELECT data FROM orders", [], |r| r.get(0))
        .unwrap();
    let order: crate::storage::commerce::Order = serde_json::from_str(&order_json).unwrap();
    assert_eq!(order.costs[0].amount, "12.50");
    assert_eq!(order.profit.profit.as_deref(), Some("2.50"));
    assert_eq!(
        fs::read(restored.join("attachments/nested/sample.bin")).unwrap(),
        [0, 1, 2, 255]
    );
    let snapshot = fs::read(restored.join(DATABASE)).unwrap();
    for marker in [
        b"PENDING-SECRET".as_slice(),
        b"DELETED-CONTENT-MUST-NOT-SURVIVE".as_slice(),
    ] {
        assert!(!snapshot.windows(marker.len()).any(|bytes| bytes == marker));
    }
    drop(db);
    drop(StagingDir(restored));
    assert!(!data.path().join(BACKUP_STAGING).exists());
    assert!(!data.path().join(".restore-staging").exists());
    assert!(!output.path().join("complete.tqbackup.partial").exists());
}

#[cfg(unix)]
#[test]
fn refuses_an_attachment_root_that_is_a_symbolic_link() {
    let _serial = crate::storage::tests::gate_serial();
    let data = synthetic_data();
    let outside = tempfile::tempdir().unwrap();
    fs::remove_dir_all(data.path().join(ATTACHMENTS)).unwrap();
    std::os::unix::fs::symlink(outside.path(), data.path().join(ATTACHMENTS)).unwrap();
    let target = outside.path().join("backup.tqbackup");
    assert!(
        create_backup(data.path(), &target).is_err(),
        "must not follow attachment root links"
    );
    assert!(!target.exists());
    assert!(!data.path().join(BACKUP_STAGING).exists());
}

#[test]
fn normalizes_attachment_names_to_nfc_before_archiving() {
    let _serial = crate::storage::tests::gate_serial();
    let data = synthetic_data();
    fs::write(
        data.path()
            .join(ATTACHMENTS)
            .join("re\u{301}sume\u{301}.txt"),
        b"abc",
    )
    .unwrap();
    let output = tempfile::tempdir().unwrap();
    let target = output.path().join("normalized.tqbackup");
    create_backup(data.path(), &target).unwrap();
    let mut zip = ZipArchive::new(File::open(target).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("attachments/résumé.txt")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "abc");
}

#[test]
fn leaves_a_preexisting_partial_file_untouched() {
    let _serial = crate::storage::tests::gate_serial();
    let data = synthetic_data();
    let output = tempfile::tempdir().unwrap();
    let target = output.path().join("occupied.tqbackup");
    let partial = output.path().join("occupied.tqbackup.partial");
    fs::write(&partial, b"another operation owns this file").unwrap();
    assert!(create_backup(data.path(), &target).is_err());
    assert_eq!(
        fs::read(partial).unwrap(),
        b"another operation owns this file"
    );
    assert!(!target.exists());
    assert!(!data.path().join(BACKUP_STAGING).exists());
}

#[test]
fn extraction_refuses_staging_outside_the_owned_restore_directory() {
    let _serial = crate::storage::tests::gate_serial();
    let data = synthetic_data();
    let output = tempfile::tempdir().unwrap();
    let target = output.path().join("source.tqbackup");
    create_backup(data.path(), &target).unwrap();
    let outside = output.path().join("must-not-create");
    assert!(verify_and_extract(data.path(), &target, &outside).is_err());
    assert!(!outside.exists());
    let existing = data.path().join(".restore-staging/existing");
    fs::create_dir_all(&existing).unwrap();
    fs::write(
        existing.join("keep"),
        b"another operation owns this staging",
    )
    .unwrap();
    assert!(verify_and_extract(data.path(), &target, &existing).is_err());
    assert_eq!(
        fs::read(existing.join("keep")).unwrap(),
        b"another operation owns this staging"
    );
}

fn archive_with_attachment(path: &Path, attachment: &str) {
    let mut manifest = serde_json::json!({
        "format":"tradequill-backup", "formatVersion":1, "product":"TradeQuill",
        "appVersion":"0.1.0", "schemaVersion":SCHEMA_VERSION, "createdAt":"2026-11-29T08:00:00.000Z",
        "sourcePlatform":"macos", "counts":{"customers":0,"orders":0,"knowledgeDocuments":0},
        "files":[]
    });
    let names = [format!("data/{DATABASE}"), attachment.to_owned()];
    manifest["files"] = serde_json::Value::Array(names.iter().map(|name| serde_json::json!({
        "path":name,"size":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    })).collect());
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    zip.start_file(MANIFEST, SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    for name in names {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(b"abc").unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn refuses_paths_that_cannot_be_restored_safely_on_both_platforms() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("unsafe.tqbackup");
    for name in [
        "attachments/a/../escape",
        "attachments/C:escape",
        "attachments/CON.txt",
        "attachments/trailing.",
        "attachments/bad?.txt",
        "attachments/e\u{301}.txt",
        "attachments/a//b",
        "attachments/a/./b",
        "other/file",
        "attachments/a\0b",
    ] {
        archive_with_attachment(&path, name);
        assert!(
            verify_archive(&path).is_err(),
            "accepted unsafe path {name:?}"
        );
    }
}

#[test]
fn rejects_archives_without_the_business_database() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("empty.tqbackup");
    let manifest = serde_json::json!({
        "format": "tradequill-backup", "formatVersion": 1, "product": "TradeQuill",
        "appVersion": "0.1.0", "schemaVersion": SCHEMA_VERSION,
        "createdAt": "2026-11-29T08:00:00.000Z", "sourcePlatform": "macos",
        "counts": { "customers": 0, "orders": 0, "knowledgeDocuments": 0 }, "files": []
    });
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    zip.start_file(MANIFEST, SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.finish().unwrap();
    assert!(
        verify_archive(&path).is_err(),
        "an archive without a database cannot restore business data"
    );
}

fn database_archive(
    path: &Path,
    bytes: &[u8],
    version: i64,
    counts: Counts,
    mutate: impl FnOnce(&mut serde_json::Value),
) {
    let mut manifest = serde_json::json!({
        "format":"tradequill-backup","formatVersion":1,"product":"TradeQuill","appVersion":"0.1.0",
        "schemaVersion":version,"createdAt":"2026-11-29T08:00:00.000Z","sourcePlatform":"windows",
        "counts":counts,"files":[{"path":"data/tradequill.sqlite3","size":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))}]
    });
    mutate(&mut manifest);
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    zip.start_file(
        MANIFEST,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.start_file(
        format!("data/{DATABASE}"),
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(bytes).unwrap();
    zip.finish().unwrap();
}

#[test]
fn verifies_and_migrates_schema_two_through_five_only_in_a_private_copy() {
    let _serial = crate::storage::tests::gate_serial();
    let target = synthetic_data();
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    for version in [2, 3, 4, 5] {
        let legacy = match version {
            4 => legacy_schema_four_data(),
            5 => legacy_schema_five_data(),
            _ => legacy_schema_data(version),
        };
        let source = fs::read(legacy.path().join(DATABASE)).unwrap();
        let archive = legacy.path().join("legacy.tqbackup");
        database_archive(
            &archive,
            &source,
            version,
            Counts {
                customers: 1,
                orders: 0,
                knowledge_documents: i64::from(version >= 4),
            },
            |_| {},
        );
        let source_archive = fs::read(&archive).unwrap();
        assert_eq!(
            verify_backup(target.path(), &archive)
                .unwrap()
                .schema_version,
            version
        );
        let staging = target.path().join(".restore-staging/migrated");
        assert_eq!(
            verify_and_extract(target.path(), &archive, &staging)
                .unwrap()
                .schema_version,
            version
        );
        let db = Connection::open(staging.join(DATABASE)).unwrap();
        assert_eq!(
            db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        assert_eq!(
            db.query_row("SELECT name FROM customers", [], |row| row
                .get::<_, String>(0))
                .unwrap(),
            "Synthetic buyer"
        );
        if version >= 4 {
            assert_knowledge_history(&db);
        }
        assert_eq!(
            db.query_row("SELECT count(*) FROM knowledge_answers", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        drop(db);
        drop(StagingDir(staging));
        assert_eq!(fs::read(&archive).unwrap(), source_archive);
        assert_eq!(fs::read(legacy.path().join(DATABASE)).unwrap(), source);
    }
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert!(!target.path().join(".restore-staging").exists());
}

#[test]
fn refuses_database_and_manifest_failures_without_changing_current_data() {
    let _serial = crate::storage::tests::gate_serial();
    let target = synthetic_data();
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let output = tempfile::tempdir().unwrap();
    for case in [
        "zero",
        "negative",
        "future-schema",
        "mismatch",
        "wrong-product",
        "missing-metadata",
        "foreign-key",
        "counts",
        "hash",
        "size",
        "future-format",
        "invalid-format",
        "migration",
        "corrupt",
    ] {
        let source = tempfile::tempdir().unwrap();
        if case != "migration" {
            super::super::initialize_database(source.path()).unwrap();
        }
        let db = Connection::open(source.path().join(DATABASE)).unwrap();
        // Deliberately forge an invalid source; production connections always enforce relations.
        db.pragma_update(None, "foreign_keys", "OFF").unwrap();
        let mut version = SCHEMA_VERSION;
        match case {
            "zero" => {
                version = 0;
                db.pragma_update(None, "user_version", 0).unwrap();
            }
            "negative" => {
                version = -1;
                db.pragma_update(None, "user_version", -1).unwrap();
            }
            "future-schema" => {
                version = SCHEMA_VERSION + 1;
                db.pragma_update(None, "user_version", version).unwrap();
            }
            "wrong-product" => {
                db.execute("UPDATE app_metadata SET value='Other'", [])
                    .unwrap();
            }
            "missing-metadata" => db.execute_batch("DROP TABLE app_metadata").unwrap(),
            "foreign-key" => {
                db.execute("INSERT INTO inquiries(customer_id,received_on,content,source,country,products_json,stage) VALUES(99,'2026-11-29','Invalid','test','US','[]','new')",[]).unwrap();
            }
            "migration" => {
                // A genuine old layout with a collision that makes its migration fail.
                version = 2;
                db.execute_batch(include_str!("../fixtures/schema2.sql"))
                    .unwrap();
                db.execute_batch("CREATE TABLE products(id INTEGER PRIMARY KEY)")
                    .unwrap();
            }
            _ => {}
        }
        drop(db);
        let mut bytes = fs::read(source.path().join(DATABASE)).unwrap();
        if case == "corrupt" {
            bytes[..16].copy_from_slice(b"Not a SQLite DB!");
        }
        let archive = output.path().join(format!("{case}.tqbackup"));
        database_archive(
            &archive,
            &bytes,
            version,
            Counts {
                customers: 0,
                orders: 0,
                knowledge_documents: 0,
            },
            |manifest| match case {
                "mismatch" => manifest["schemaVersion"] = (SCHEMA_VERSION - 1).into(),
                "counts" => manifest["counts"]["customers"] = 1.into(),
                "hash" => manifest["files"][0]["sha256"] = "0".repeat(64).into(),
                "size" => manifest["files"][0]["size"] = 1.into(),
                "future-format" => manifest["formatVersion"] = 2.into(),
                "invalid-format" => manifest["formatVersion"] = 0.into(),
                _ => {}
            },
        );
        let archive_bytes = fs::read(&archive).unwrap();
        let error = verify_backup(target.path(), &archive).expect_err(case);
        if case.starts_with("future-") {
            assert!(error.contains("升级应用"), "{case}: {error}");
        }
        if case == "migration" {
            assert!(
                error.contains("products") && error.contains("already exists"),
                "{error}"
            );
        }
        assert_eq!(
            fs::read(target.path().join(DATABASE)).unwrap(),
            original,
            "{case}"
        );
        assert_eq!(fs::read(&archive).unwrap(), archive_bytes, "{case}");
        assert!(!target.path().join(".restore-staging").exists(), "{case}");
    }
}

#[test]
fn refuses_zip_and_manifest_inconsistencies_before_any_extraction() {
    let root = tempfile::tempdir().unwrap();
    let original = root.path().join("baseline.tqbackup");
    archive_with_attachment(&original, "attachments/a.txt");
    assert!(verify_archive(&original).is_ok());
    for case in [
        "extra",
        "missing",
        "duplicate-list",
        "directory",
        "link",
        "manifest-link",
        "manifest-limit",
        "case-collision",
        "file-directory",
        "duplicate-zip",
        "truncated",
        "not-zip",
    ] {
        let path = root.path().join(format!("{case}.tqbackup"));
        let mut source = ZipArchive::new(File::open(&original).unwrap()).unwrap();
        let mut entries = Vec::new();
        for index in 0..source.len() {
            let mut entry = source.by_index(index).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            entries.push((name, bytes));
        }
        let mut manifest: serde_json::Value = serde_json::from_slice(&entries[0].1).unwrap();
        match case {
            "extra" => entries.push(("attachments/extra".into(), b"abc".to_vec())),
            "missing" => {
                entries.pop();
            }
            "duplicate-list" => {
                let duplicate = manifest["files"][1].clone();
                manifest["files"].as_array_mut().unwrap().push(duplicate);
            }
            "directory" => {
                entries[2].0 = "attachments/folder/".into();
                manifest["files"][1]["path"] = "attachments/folder/".into();
            }
            "manifest-limit" => manifest["padding"] = "x".repeat(MANIFEST_LIMIT as usize).into(),
            "case-collision" | "file-directory" | "duplicate-zip" => {
                let name = if case == "case-collision" {
                    "attachments/A.txt"
                } else if case == "file-directory" {
                    "attachments/a.txt/child"
                } else {
                    "attachments/b.txt"
                };
                entries.push((name.into(), b"abc".to_vec()));
                let mut listed = manifest["files"][1].clone();
                listed["path"] = name.into();
                manifest["files"].as_array_mut().unwrap().push(listed);
            }
            _ => {}
        }
        entries[0].1 = serde_json::to_vec(&manifest).unwrap();
        let mut writer = ZipWriter::new(File::create(&path).unwrap());
        for (name, bytes) in entries {
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            if (case == "link" && name == "attachments/a.txt")
                || (case == "manifest-link" && name == MANIFEST)
            {
                writer.add_symlink(name, "abc", options).unwrap();
            } else {
                writer.start_file(name, options).unwrap();
                writer.write_all(&bytes).unwrap();
            }
        }
        writer.finish().unwrap();
        if case == "duplicate-zip" {
            let mut bytes = fs::read(&path).unwrap();
            let old = b"attachments/b.txt";
            let new = b"attachments/a.txt";
            for offset in 0..=bytes.len() - old.len() {
                if &bytes[offset..offset + old.len()] == old {
                    bytes[offset..offset + new.len()].copy_from_slice(new);
                }
            }
            fs::write(&path, bytes).unwrap();
        }
        if case == "truncated" {
            let mut bytes = fs::read(&path).unwrap();
            bytes.truncate(bytes.len() / 2);
            fs::write(&path, bytes).unwrap();
        }
        if case == "not-zip" {
            fs::write(&path, b"not a ZIP").unwrap();
        }
        assert!(verify_archive(&path).is_err(), "{case}");
    }
}

#[test]
fn output_failures_clean_only_this_operations_temporary_files() {
    let _serial = crate::storage::tests::gate_serial();
    let data = synthetic_data();
    let original = fs::read(data.path().join(DATABASE)).unwrap();
    assert!(create_backup(data.path(), &data.path().join("inside.tqbackup")).is_err());
    let output = tempfile::tempdir().unwrap();
    let target = output.path().join("blocked.tqbackup");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep"), b"existing destination").unwrap();
    assert!(create_backup(data.path(), &target).is_err());
    assert_eq!(
        fs::read(target.join("keep")).unwrap(),
        b"existing destination"
    );
    assert!(!output.path().join("blocked.tqbackup.partial").exists());
    assert!(!data.path().join(BACKUP_STAGING).exists());
    assert_eq!(fs::read(data.path().join(DATABASE)).unwrap(), original);
}

fn synthetic_pdf(version: i64) -> Vec<u8> {
    use pdf_writer::{Content, Name, Pdf, Rect, Ref, Str};
    let mut pdf = Pdf::new();
    pdf.catalog(Ref::new(1)).pages(Ref::new(2));
    pdf.pages(Ref::new(2)).kids([Ref::new(3)]).count(1);
    pdf.page(Ref::new(3))
        .parent(Ref::new(2))
        .media_box(Rect::new(0.0, 0.0, 612.0, 792.0))
        .contents(Ref::new(4))
        .resources()
        .fonts()
        .pair(Name(b"F1"), Ref::new(5));
    pdf.type1_font(Ref::new(5)).base_font(Name(b"Helvetica"));
    let mut content = Content::new();
    content
        .begin_text()
        .set_font(Name(b"F1"), 12.0)
        .next_line(72.0, 720.0)
        .show(Str(format!("Synthetic manual version {version}").as_bytes()))
        .end_text();
    pdf.stream(Ref::new(4), &content.finish());
    pdf.finish()
}
