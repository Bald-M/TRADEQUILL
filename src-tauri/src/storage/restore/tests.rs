use super::*;

#[test]
fn prepares_then_restores_the_verified_archive_without_reopening_its_source() {
    let _serial = crate::storage::tests::gate_serial();
    let source = tempfile::tempdir().unwrap();
    initialize(source.path().into()).unwrap();
    let db = configured_connection(&source.path().join(DATABASE)).unwrap();
    db.execute("INSERT INTO customers(name) VALUES('Archived buyer')", [])
        .unwrap();
    drop(db);
    fs::write(source.path().join(ATTACHMENTS).join("sample.bin"), [0, 255]).unwrap();
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = tempfile::tempdir().unwrap();
    initialize(target.path().into()).unwrap();
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    assert_eq!(prepared.backup.counts.customers, 1);
    assert_eq!(prepared.current.customers, 0);
    assert_eq!(prepared.target_schema_version, SCHEMA_VERSION);
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert!(!target.path().join(backup::SAFETY_BACKUPS).exists());
    fs::remove_file(archive).unwrap();
    let result = runtime
        .confirm_restore(target.path(), &prepared.token)
        .unwrap();
    assert!(target
        .path()
        .join(backup::SAFETY_BACKUPS)
        .join(result.safety_backup_file_name)
        .exists());
    assert_eq!(
        crate::storage::business_snapshot(target.path().into())
            .unwrap()
            .customers[0]
            .name,
        "Archived buyer"
    );
    assert_eq!(
        fs::read(target.path().join(ATTACHMENTS).join("sample.bin")).unwrap(),
        [0, 255]
    );
    assert!(leftovers(target.path()).is_empty());
    assert!(runtime
        .confirm_restore(target.path(), &prepared.token)
        .is_err());
}

#[cfg(unix)]
#[test]
fn initialization_through_an_alias_keeps_a_live_preparation() {
    let _serial = crate::storage::tests::gate_serial();
    let source = tempfile::tempdir().unwrap();
    initialize(source.path().into()).unwrap();
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = tempfile::tempdir().unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    let alias = output.path().join("workspace-alias");
    std::os::unix::fs::symlink(target.path(), &alias).unwrap();
    initialize(alias).unwrap();
    runtime
        .confirm_restore(target.path(), &prepared.token)
        .expect("live preparation survives alias initialization");
}

#[test]
fn startup_refuses_invalid_journal_identity_without_mutating_data() {
    let _serial = crate::storage::tests::gate_serial();
    for (id, previous) in [
        ("../outside", ".restore-previous/../outside"),
        ("/outside", ".restore-previous//outside"),
        ("1\\outside", ".restore-previous/1\\outside"),
        ("20261130120000123-0", ".restore-previous/another-id"),
    ] {
        let target = tempfile::tempdir().unwrap();
        initialize(target.path().into()).unwrap();
        let original = fs::read(target.path().join(DATABASE)).unwrap();
        let journal = serde_json::to_vec(
            &serde_json::json!({"id":id,"state":"swapping","previous":previous}),
        )
        .unwrap();
        fs::write(target.path().join(JOURNAL), &journal).unwrap();
        assert!(initialize(target.path().into()).is_err(), "{id}");
        assert_eq!(
            fs::read(target.path().join(DATABASE)).unwrap(),
            original,
            "{id}"
        );
        assert_eq!(
            fs::read(target.path().join(JOURNAL)).unwrap(),
            journal,
            "{id}"
        );
    }
}

fn named_data(name: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    initialize(root.path().into()).unwrap();
    configured_connection(&root.path().join(DATABASE))
        .unwrap()
        .execute("INSERT INTO customers(name) VALUES(?1)", [name])
        .unwrap();
    fs::write(root.path().join(ATTACHMENTS).join("owner.txt"), name).unwrap();
    root
}

struct RestartState;
impl Drop for RestartState {
    fn drop(&mut self) {
        crate::storage::NEEDS_RESTART.store(false, Ordering::Relaxed);
    }
}

#[test]
fn a_commit_sync_failure_preserves_originals_and_never_rolls_back_under_committed_state() {
    let _serial = crate::storage::tests::gate_serial();
    let _restart = RestartState;
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    let error = runtime
        .confirm_with(target.path(), &prepared.token, &|step| {
            if step == Step::CommittedJournalInstalled {
                Err("simulated directory sync failure".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert!(
        error.contains("重启") && error.contains("恢复前-"),
        "{error}"
    );
    assert!(!error.contains("已保留原有数据"), "{error}");
    assert!(crate::storage::shared_access().is_err());
    let journal: Journal =
        serde_json::from_slice(&fs::read(target.path().join(JOURNAL)).unwrap()).unwrap();
    assert!(journal.state == JournalState::Committed);
    assert_eq!(
        fs::read(
            target
                .path()
                .join(RESTORE_PREVIOUS)
                .join(journal.id)
                .join(DATABASE)
        )
        .unwrap(),
        original
    );
    assert_eq!(
        fs::read(target.path().join(ATTACHMENTS).join("owner.txt")).unwrap(),
        b"Archived buyer"
    );
    crate::storage::NEEDS_RESTART.store(false, Ordering::Relaxed);
    initialize(target.path().into()).unwrap();
    assert_eq!(
        crate::storage::business_snapshot(target.path().into())
            .unwrap()
            .customers[0]
            .name,
        "Archived buyer"
    );
    assert!(leftovers(target.path()).is_empty());
}

#[test]
fn orphan_originals_remain_until_explicit_cleanup_and_active_recovery_is_protected() {
    let _serial = crate::storage::tests::gate_serial();
    let target = named_data("Original buyer");
    let id = unique_id();
    let previous = target.path().join(RESTORE_PREVIOUS).join(&id);
    fs::create_dir_all(&previous).unwrap();
    fs::write(previous.join("sensitive-original"), b"keep until confirmed").unwrap();
    fs::write(
        target.path().join(format!("{JOURNAL}.tmp")),
        b"unfinished journal",
    )
    .unwrap();
    initialize(target.path().into()).unwrap();
    assert!(has_restore_previous(target.path()));
    assert_eq!(
        fs::read(previous.join("sensitive-original")).unwrap(),
        b"keep until confirmed"
    );
    assert!(!target.path().join(format!("{JOURNAL}.tmp")).exists());
    write_journal(target.path(), &id, JournalState::Swapping).unwrap();
    assert!(cleanup_restore_previous(target.path()).is_err());
    assert!(previous.exists());
    fs::remove_file(target.path().join(JOURNAL)).unwrap();
    cleanup_restore_previous(target.path()).unwrap();
    assert!(!has_restore_previous(target.path()));
    assert_eq!(
        fs::read(target.path().join(ATTACHMENTS).join("owner.txt")).unwrap(),
        b"Original buyer"
    );
}

const fn amazon_ops_tables() -> [&'static str; 10] {
    [
        "ops_audit_log",
        "ops_calculations",
        "ops_candidates",
        "ops_evidence",
        "ops_metrics",
        "ops_params",
        "ops_suggestions",
        "ops_task_runs",
        "ops_tasks",
        "ops_usage",
    ]
}

fn business_tables(
    data_dir: &Path,
) -> std::collections::BTreeMap<String, Vec<Vec<rusqlite::types::Value>>> {
    let db = configured_connection(&data_dir.join(DATABASE)).unwrap();
    let tables: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name != 'knowledge_import_previews' ORDER BY name").unwrap()
        .query_map([], |row| row.get(0)).unwrap().collect::<Result<_,_>>().unwrap();
    tables
        .into_iter()
        .map(|table| {
            let mut statement = db
                .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid"))
                .unwrap();
            let width = statement.column_count();
            let rows = statement
                .query_map([], |row| {
                    (0..width)
                        .map(|column| row.get(column))
                        .collect::<Result<Vec<rusqlite::types::Value>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            (table, rows)
        })
        .collect()
}

fn attachment_hashes(directory: &Path) -> std::collections::BTreeMap<String, String> {
    use sha2::{Digest, Sha256};
    fn visit(root: &Path, current: &Path, result: &mut std::collections::BTreeMap<String, String>) {
        for entry in fs::read_dir(current).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, result);
            } else {
                result.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    format!("{:x}", Sha256::digest(fs::read(path).unwrap())),
                );
            }
        }
    }
    let mut result = std::collections::BTreeMap::new();
    visit(directory, directory, &mut result);
    result
}

#[test]
fn restores_all_business_tables_pdf_versions_history_and_attachment_hashes() {
    let _serial = crate::storage::tests::gate_serial();
    let data = backup::tests::synthetic_data();
    let expected_answers = crate::catalog::answers::list_answers(data.path().into()).unwrap();
    assert_eq!(
        expected_answers.len(),
        1,
        "the full backup fixture must contain a saved manual answer"
    );
    let original_answer = &expected_answers[0];
    assert_eq!(
        original_answer.draft.body,
        "Manual fixture answer: product code SYN-01."
    );
    assert_eq!(
        original_answer.draft.citations[0].selection.quote,
        "产品编号：SYN-01"
    );
    let expected_answer_json = serde_json::to_value(&expected_answers).unwrap();
    let db = configured_connection(&data.path().join(DATABASE)).unwrap();
    let legacy = include_str!("../fixtures/schema_v2.sql");
    db.execute_batch(&legacy[legacy.find("INSERT INTO customers(").unwrap()..])
        .unwrap();
    let expected_versions: Vec<(i64, i64, Vec<u8>)> = db
        .prepare(
            "SELECT v.version,v.content_id,c.file_bytes FROM knowledge_versions v
         JOIN knowledge_contents c ON c.id=v.content_id ORDER BY v.version",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(expected_versions.len(), 3);
    assert_ne!(expected_versions[0].1, expected_versions[1].1);
    assert_eq!(expected_versions[1].1, expected_versions[2].1);
    assert_eq!(expected_versions[1].2, expected_versions[2].2);
    assert_eq!(
        db.query_row("SELECT count(*) FROM knowledge_contents", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    db.execute(
        "INSERT INTO competitor_reports(request_key,payload_hash,data) VALUES('qa-report','qa-hash','{\"synthetic\":true}')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO ops_tasks(id,module,title,input,status,updated_by,updated_at)
         VALUES('qa-task','selection','qa','{}','todo','human:local','2026-12-05T00:00:00Z')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO competitor_pages(name,model,company,url,title,text,truncated,retrieved_at)
         VALUES('qa','','','https://example.com/','t','x',0,'2026-12-02T00:00:00Z')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO chat_sessions(title,provider,model,created_at,updated_at)
         VALUES('qa','deepseek','deepseek-chat','2026-12-07T00:00:00Z','2026-12-07T00:00:00Z')",
        [],
    )
    .unwrap();
    drop(db);
    let expected = business_tables(data.path());
    assert_eq!(
        expected.len(),
        43,
        "all tables except transient previews, including SQLite sequence and residue fixture"
    );
    assert_eq!(expected["competitor_reports"].len(), 1);
    assert_eq!(expected["knowledge_answers"].len(), 1);
    assert_eq!(expected["competitor_pages"].len(), 1);
    assert_eq!(expected["ops_tasks"].len(), 1);
    assert_eq!(expected["chat_sessions"].len(), 1);
    let expected_files = attachment_hashes(&data.path().join(ATTACHMENTS));
    let output = tempfile::tempdir().unwrap();
    let archive = output
        .path()
        .join(format!("full-schema{SCHEMA_VERSION}.tqbackup"));
    backup::create_backup(data.path(), &archive).unwrap();
    assert_eq!(
        original_answer.draft.generation.as_ref().unwrap().model,
        "synthetic-backup-model"
    );
    let original_archive = fs::read(&archive).unwrap();
    let db = configured_connection(&data.path().join(DATABASE)).unwrap();
    db.execute_batch("UPDATE customers SET name='Changed'; DELETE FROM knowledge_content_pages; UPDATE knowledge_contents SET file_bytes=X'00'; DELETE FROM reminder_deliveries; DELETE FROM competitor_reports; INSERT INTO customers(name) VALUES('Target only');").unwrap();
    drop(db);
    crate::catalog::answers::save_answer(
        data.path().into(),
        crate::catalog::answers::SaveInput {
            generation: original_answer.draft.generation.clone(),
            id: Some(original_answer.id),
            expected_revision: Some(original_answer.revision),
            request_key: "synthetic-backup-answer-0001".into(),
            question: original_answer.draft.question.clone(),
            body: "Changed target manual answer; retain this in the safety backup.".into(),
            scope: original_answer.draft.scope.clone(),
            citations: original_answer
                .draft
                .citations
                .iter()
                .map(|citation| citation.selection.clone())
                .collect(),
        },
    )
    .unwrap();
    fs::remove_file(data.path().join("attachments/nested/sample.bin")).unwrap();
    fs::write(data.path().join("attachments/target-only.bin"), b"target").unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(data.path(), &archive).unwrap();
    assert_eq!(prepared.backup.schema_version, SCHEMA_VERSION);
    assert_eq!(prepared.target_schema_version, SCHEMA_VERSION);
    assert_eq!(prepared.backup.counts.customers, 2);
    assert_eq!(prepared.current.customers, 3);
    configured_connection(&data.path().join(DATABASE))
        .unwrap()
        .execute("INSERT INTO customers(name) VALUES('After preview')", [])
        .unwrap();
    let before_answers = crate::catalog::answers::list_answers(data.path().into()).unwrap();
    assert_eq!(before_answers[0].revision, 2);
    assert_eq!(
        before_answers[0].draft.body,
        "Changed target manual answer; retain this in the safety backup."
    );
    let before_answer_json = serde_json::to_value(before_answers).unwrap();
    let before_confirm = business_tables(data.path());
    let before_files = attachment_hashes(&data.path().join(ATTACHMENTS));
    let result = runtime
        .confirm_restore(data.path(), &prepared.token)
        .unwrap();
    assert_eq!(business_tables(data.path()), expected);
    assert_eq!(
        serde_json::to_value(crate::catalog::answers::list_answers(data.path().into()).unwrap())
            .unwrap(),
        expected_answer_json
    );
    let restored = configured_connection(&data.path().join(DATABASE)).unwrap();
    let actual_versions: Vec<(i64, i64, Vec<u8>)> = restored
        .prepare(
            "SELECT v.version,v.content_id,c.file_bytes FROM knowledge_versions v
         JOIN knowledge_contents c ON c.id=v.content_id ORDER BY v.version",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(actual_versions, expected_versions);
    assert_eq!(
        restored
            .query_row(
                "SELECT current_version FROM knowledge_documents WHERE id=1",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        3
    );
    drop(restored);
    assert_eq!(
        attachment_hashes(&data.path().join(ATTACHMENTS)),
        expected_files
    );
    assert_eq!(fs::read(&archive).unwrap(), original_archive);
    assert_eq!(
        crate::storage::business_snapshot(data.path().into())
            .unwrap()
            .customers
            .len(),
        2
    );
    let commerce = crate::storage::commerce::commerce_snapshot(data.path().into()).unwrap();
    assert_eq!(
        commerce.orders[0].data.profit.profit.as_deref(),
        Some("2.50")
    );
    assert!(
        crate::storage::commerce::order_history(data.path().into(), commerce.orders[0].id)
            .unwrap()
            .len()
            >= 2
    );
    let safety = data
        .path()
        .join(backup::SAFETY_BACKUPS)
        .join(result.safety_backup_file_name);
    let extracted = data.path().join(RESTORE_STAGING).join(unique_id());
    backup::verify_and_extract(data.path(), &safety, &extracted).unwrap();
    assert_eq!(business_tables(&extracted), before_confirm);
    assert_eq!(
        serde_json::to_value(crate::catalog::answers::list_answers(extracted.clone()).unwrap())
            .unwrap(),
        before_answer_json
    );
    assert_eq!(
        attachment_hashes(&extracted.join(ATTACHMENTS)),
        before_files
    );
    drop(StagingDir(extracted));
    assert!(leftovers(data.path()).is_empty());
}

#[test]
fn refuses_ephemeral_sources_before_startup_cleanup_can_remove_them() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = tempfile::tempdir().unwrap();
    let selected = target
        .path()
        .join(RESTORE_STAGING)
        .join(unique_id())
        .join("source.tqbackup");
    fs::create_dir_all(selected.parent().unwrap()).unwrap();
    let bytes = fs::read(archive).unwrap();
    fs::write(&selected, &bytes).unwrap();
    assert!(RestoreRuntime::default()
        .prepare_restore(target.path(), &selected)
        .is_err());
    assert_eq!(fs::read(selected).unwrap(), bytes);
    assert!(!target.path().join(DATABASE).exists());
}

#[test]
fn repeats_restore_and_can_restore_the_oldest_safety_archive_during_rotation() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let expected = business_tables(source.path());
    let runtime = RestoreRuntime::default();
    let mut names = Vec::new();
    for _ in 0..4 {
        let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
        names.push(
            runtime
                .confirm_restore(target.path(), &prepared.token)
                .unwrap()
                .safety_backup_file_name,
        );
        assert_eq!(business_tables(target.path()), expected);
    }
    let safety_dir = target.path().join(backup::SAFETY_BACKUPS);
    assert_eq!(
        names
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        4
    );
    assert_eq!(fs::read_dir(&safety_dir).unwrap().count(), 3);
    assert!(!safety_dir.join(&names[0]).exists());
    let oldest = safety_dir.join(&names[1]);
    let prepared = runtime.prepare_restore(target.path(), &oldest).unwrap();
    let last = runtime
        .confirm_restore(target.path(), &prepared.token)
        .unwrap();
    // Managed safety archives still follow the specified newest-three policy. Preparation owns
    // the verified bytes even when the source archive rotates out during the safety snapshot.
    assert!(!oldest.exists());
    assert_eq!(business_tables(target.path()), expected);
    assert_eq!(fs::read_dir(&safety_dir).unwrap().count(), 3);
    for name in [&names[2], &names[3], &last.safety_backup_file_name] {
        backup::verify_backup(target.path(), &safety_dir.join(name)).unwrap();
    }
}

#[test]
fn cancellation_expiry_and_wrong_workspace_never_mutate_current_data() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let other = named_data("Another workspace");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    let first = runtime.prepare_restore(target.path(), &archive).unwrap();
    let second = runtime.prepare_restore(target.path(), &archive).unwrap();
    assert_eq!(
        fs::read_dir(target.path().join(RESTORE_STAGING))
            .unwrap()
            .count(),
        2
    );
    assert!(runtime.cancel_restore("../../tradequill.sqlite3").is_err());
    runtime.cancel_restore(&first.token).unwrap();
    assert!(runtime
        .confirm_restore(target.path(), &first.token)
        .is_err());
    assert_eq!(
        fs::read_dir(target.path().join(RESTORE_STAGING))
            .unwrap()
            .count(),
        1
    );
    assert!(runtime
        .confirm_restore(other.path(), &second.token)
        .is_err());
    let expired = runtime
        .prepare_at(
            target.path(),
            &archive,
            Instant::now() - Duration::from_secs(901),
        )
        .unwrap();
    assert!(runtime
        .confirm_restore(target.path(), &expired.token)
        .is_err());
    assert_eq!(
        fs::read_dir(target.path().join(RESTORE_STAGING))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert!(!target.path().join(backup::SAFETY_BACKUPS).exists());
    runtime.cancel_restore(&second.token).unwrap();
    assert!(!target.path().join(RESTORE_STAGING).exists());
    assert!(runtime.cancel_restore(&second.token).is_err());
    let pending = runtime.prepare_restore(target.path(), &archive).unwrap();
    drop(runtime);
    assert!(!target.path().join(RESTORE_STAGING).exists());
    assert!(RestoreRuntime::default()
        .confirm_restore(target.path(), &pending.token)
        .is_err());
}

#[test]
fn cancellation_succeeds_if_the_owned_staging_directory_is_already_gone() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    fs::remove_dir_all(target.path().join(RESTORE_STAGING)).unwrap();

    runtime.cancel_restore(&prepared.token).unwrap();
    assert!(runtime
        .confirm_restore(target.path(), &prepared.token)
        .is_err());
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert_eq!(
        fs::read(target.path().join("attachments/owner.txt")).unwrap(),
        b"Original buyer"
    );
    assert!(!target.path().join(backup::SAFETY_BACKUPS).exists());
    assert!(leftovers(target.path()).is_empty());
}

#[test]
fn concurrent_confirmation_and_cancellation_consume_a_token_only_once() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    for cancel in [false, true] {
        let target = named_data("Original buyer");
        let runtime = RestoreRuntime::default();
        let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
        let barrier = std::sync::Barrier::new(2);
        let (confirmed, other_succeeded) = std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                barrier.wait();
                runtime.confirm_restore(target.path(), &prepared.token)
            });
            let second = scope.spawn(|| {
                barrier.wait();
                if cancel {
                    runtime.cancel_restore(&prepared.token).is_ok()
                } else {
                    runtime
                        .confirm_restore(target.path(), &prepared.token)
                        .is_ok()
                }
            });
            (first.join().unwrap().is_ok(), second.join().unwrap())
        });
        assert_ne!(confirmed, other_succeeded);
        let backups = fs::read_dir(target.path().join(backup::SAFETY_BACKUPS))
            .map(|entries| entries.count())
            .unwrap_or(0);
        assert_eq!(backups, usize::from(confirmed || !cancel));
        assert!(!target.path().join(RESTORE_STAGING).exists());
        let expected = if confirmed || !cancel {
            b"Archived buyer".as_slice()
        } else {
            b"Original buyer".as_slice()
        };
        assert_eq!(
            fs::read(target.path().join("attachments/owner.txt")).unwrap(),
            expected
        );
    }
}

#[cfg(unix)]
#[test]
fn cancellation_reports_cleanup_failure_without_blocking_live_data_and_startup_retries() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    let staged = fs::read_dir(target.path().join(RESTORE_STAGING))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let permissions = UnixPermissionsGuard::set(&staged, 0o555);

    let error = runtime.cancel_restore(&prepared.token).unwrap_err();
    assert!(error.contains("暂存") && error.contains("重启"), "{error}");
    assert!(staged.exists());
    assert!(runtime
        .confirm_restore(target.path(), &prepared.token)
        .is_err());
    assert!(runtime.cancel_restore(&prepared.token).is_err());
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert_eq!(
        fs::read(target.path().join("attachments/owner.txt")).unwrap(),
        b"Original buyer"
    );
    assert_eq!(
        crate::storage::business_snapshot(target.path().into())
            .unwrap()
            .customers[0]
            .name,
        "Original buyer"
    );
    assert!(!target.path().join(backup::SAFETY_BACKUPS).exists());
    assert!(!target.path().join(JOURNAL).exists());
    assert!(!target.path().join(RESTORE_PREVIOUS).exists());

    drop(permissions);
    // A new process starts with no identities already swept for orphan staging directories.
    let identity = target.path().canonicalize().unwrap();
    CLEANED_DIRS
        .lock()
        .unwrap()
        .retain(|directory| directory != &identity);
    initialize(target.path().into()).unwrap();
    assert!(!target.path().join(RESTORE_STAGING).exists());
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert_eq!(
        fs::read(target.path().join("attachments/owner.txt")).unwrap(),
        b"Original buyer"
    );
}

#[test]
fn pruning_expired_preparations_cannot_delete_an_active_confirmation() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let runtime = RestoreRuntime::default();
    let active = runtime.prepare_restore(target.path(), &archive).unwrap();
    let expired = runtime
        .prepare_at(
            target.path(),
            &archive,
            Instant::now() - Duration::from_secs(901),
        )
        .unwrap();
    let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
    let (resume_tx, resume_rx) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let runtime = &runtime;
        let target = &target;
        let active = &active;
        let confirming = scope.spawn(move || {
            runtime.confirm_with(target.path(), &active.token, &|step| {
                if step == Step::MovedAside {
                    arrived_tx.send(()).unwrap();
                    resume_rx.recv().unwrap();
                }
                Ok(())
            })
        });
        arrived_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(crate::storage::shared_access().is_err());
        assert!(runtime.cancel_restore(&expired.token).is_err());
        assert!(runtime.cancel_restore(&active.token).is_err());
        resume_tx.send(()).unwrap();
        confirming.join().unwrap().unwrap();
    });
    assert_eq!(
        fs::read(target.path().join("attachments/owner.txt")).unwrap(),
        b"Archived buyer"
    );
    assert!(leftovers(target.path()).is_empty());
}

#[test]
fn safety_backup_failure_and_every_swap_failure_preserve_original_bytes() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    fs::write(
        target.path().join(backup::SAFETY_BACKUPS),
        b"blocked directory",
    )
    .unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    assert!(runtime
        .confirm_restore(target.path(), &prepared.token)
        .unwrap_err()
        .contains("安全备份"));
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert!(leftovers(target.path()).is_empty());
    for failure in [
        Step::SwappingJournalInstalled,
        Step::DatabaseMovedAside,
        Step::MovedAside,
        Step::DatabaseMovedIn,
        Step::MovedIn,
        Step::Opened,
    ] {
        let target = named_data("Original buyer");
        let original = fs::read(target.path().join(DATABASE)).unwrap();
        let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
        let error = runtime
            .confirm_with(target.path(), &prepared.token, &|step| {
                if step == failure {
                    Err("simulated swap failure".into())
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert!(
            error.contains("已保留原有数据") && error.contains("恢复前-"),
            "{failure:?}: {error}"
        );
        assert_eq!(
            fs::read(target.path().join(DATABASE)).unwrap(),
            original,
            "{failure:?}"
        );
        assert_eq!(
            fs::read(target.path().join("attachments/owner.txt")).unwrap(),
            b"Original buyer"
        );
        assert_eq!(
            fs::read_dir(target.path().join(backup::SAFETY_BACKUPS))
                .unwrap()
                .count(),
            1
        );
        assert!(leftovers(target.path()).is_empty(), "{failure:?}");
        assert!(runtime
            .confirm_restore(target.path(), &prepared.token)
            .is_err());
        crate::storage::business_snapshot(target.path().into()).unwrap();
    }
}

fn database_archive(
    path: &Path,
    bytes: &[u8],
    version: i64,
    mutate: impl FnOnce(&mut serde_json::Value),
) {
    use sha2::{Digest, Sha256};
    let mut manifest = serde_json::json!({
        "format":"tradequill-backup", "formatVersion":1, "product":"TradeQuill", "appVersion":"0.1.0",
        "schemaVersion":version, "createdAt":"2026-11-29T08:00:00.000Z", "sourcePlatform":"windows",
        "counts":{"customers":1,"orders":0,"knowledgeDocuments":0},
        "files":[{"path":"data/tradequill.sqlite3","size":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))}]
    });
    mutate(&mut manifest);
    write_zip(
        path,
        &[
            (
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            ),
            (format!("data/{DATABASE}"), bytes.to_vec()),
        ],
    );
}

fn write_zip(path: &Path, entries: &[(String, Vec<u8>)]) {
    let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
    for (name, bytes) in entries {
        archive
            .start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap();
}

#[test]
fn schema_two_and_three_archives_migrate_only_the_verified_copy() {
    let _serial = crate::storage::tests::gate_serial();
    for version in [2, 3] {
        let source = tempfile::tempdir().unwrap();
        let mut db = configured_connection(&source.path().join(DATABASE)).unwrap();
        db.execute_batch(include_str!("../fixtures/schema2.sql"))
            .unwrap();
        db.execute("INSERT INTO customers(name) VALUES('Legacy buyer')", [])
            .unwrap();
        if version == 3 {
            let transaction = db.transaction().unwrap();
            crate::catalog::migrate(&transaction).unwrap();
            transaction.pragma_update(None, "user_version", 3).unwrap();
            transaction.commit().unwrap();
        }
        drop(db);
        let original_db = fs::read(source.path().join(DATABASE)).unwrap();
        let archive = source.path().join("legacy.tqbackup");
        database_archive(&archive, &original_db, version, |_| {});
        let original_archive = fs::read(&archive).unwrap();
        let target = named_data("Original buyer");
        let runtime = RestoreRuntime::default();
        let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
        assert_eq!(prepared.backup.schema_version, version);
        assert_eq!(prepared.backup.source_platform, "windows");
        assert_eq!(prepared.target_schema_version, SCHEMA_VERSION);
        runtime
            .confirm_restore(target.path(), &prepared.token)
            .unwrap();
        assert_eq!(
            initialize(target.path().into()).unwrap().schema_version,
            SCHEMA_VERSION
        );
        assert_eq!(
            crate::storage::business_snapshot(target.path().into())
                .unwrap()
                .customers[0]
                .name,
            "Legacy buyer"
        );
        assert_eq!(fs::read(&archive).unwrap(), original_archive);
        assert_eq!(fs::read(source.path().join(DATABASE)).unwrap(), original_db);
        assert!(leftovers(target.path()).is_empty());
    }
}

#[test]
fn a_genuine_schema_four_archive_restores_pdf_history_as_shared_content() {
    let _serial = crate::storage::tests::gate_serial();
    let source = backup::tests::legacy_schema_four_data();
    let db = configured_connection(&source.path().join(DATABASE)).unwrap();
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='knowledge_contents'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    type Version = (i64, String, String, String, String, Vec<u8>);
    let versions = |db: &Connection, sql: &str| -> Vec<Version> {
        db.prepare(sql)
            .unwrap()
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let pages = |db: &Connection, sql: &str| -> Vec<(i64, i64, String)> {
        db.prepare(sql)
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let expected_versions = versions(&db,
        "SELECT version,format,file_name,digest,created_at,file_bytes FROM knowledge_versions ORDER BY version");
    let expected_pages = pages(
        &db,
        "SELECT version,page,text FROM knowledge_pages ORDER BY version,page",
    );
    assert_eq!(expected_versions.len(), 3);
    assert_ne!(expected_versions[0].5, expected_versions[1].5);
    assert_eq!(expected_versions[1].5, expected_versions[2].5);
    assert!(expected_versions
        .iter()
        .all(|version| version.5.starts_with(b"%PDF-")));
    assert_eq!(
        expected_pages,
        vec![
            (1, 1, "Version one".into()),
            (2, 1, "Version two".into()),
            (2, 2, "Second page".into()),
            (3, 1, "Version two".into()),
            (3, 2, "Second page".into()),
        ]
    );
    let expected_customers: Vec<String> = db
        .prepare("SELECT name FROM customers ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    drop(db);
    let original_database = fs::read(source.path().join(DATABASE)).unwrap();
    // Build an old-format snapshot on a separate copy: transient previews and free pages never
    // belong to a backup, and opening it through today's startup would upgrade it prematurely.
    let snapshot = tempfile::tempdir().unwrap();
    let snapshot_database = snapshot.path().join(DATABASE);
    fs::write(&snapshot_database, &original_database).unwrap();
    let copied = configured_connection(&snapshot_database).unwrap();
    copied
        .execute_batch("DELETE FROM knowledge_import_previews; VACUUM;")
        .unwrap();
    drop(copied);
    let archive = source.path().join("genuine-schema4.tqbackup");
    database_archive(
        &archive,
        &fs::read(snapshot_database).unwrap(),
        4,
        |manifest| {
            manifest["counts"]["knowledgeDocuments"] = 1.into();
        },
    );
    let original_archive = fs::read(&archive).unwrap();
    let target = named_data("Original buyer");
    let original_target = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    assert_eq!(prepared.backup.schema_version, 4);
    assert_eq!(prepared.backup.counts.knowledge_documents, 1);
    assert_eq!(prepared.target_schema_version, SCHEMA_VERSION);
    assert_eq!(
        fs::read(target.path().join(DATABASE)).unwrap(),
        original_target
    );
    assert!(!target.path().join(backup::SAFETY_BACKUPS).exists());
    let result = runtime
        .confirm_restore(target.path(), &prepared.token)
        .unwrap();
    let restored = configured_connection(&target.path().join(DATABASE)).unwrap();
    assert_eq!(
        restored
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    assert_eq!(versions(&restored,
        "SELECT v.version,v.format,v.file_name,v.digest,v.created_at,c.file_bytes FROM knowledge_versions v
         JOIN knowledge_contents c ON c.id=v.content_id ORDER BY v.version"), expected_versions);
    assert_eq!(
        pages(
            &restored,
            "SELECT v.version,p.page,p.text FROM knowledge_versions v
         JOIN knowledge_content_pages p ON p.content_id=v.content_id ORDER BY v.version,p.page"
        ),
        expected_pages
    );
    let references: Vec<i64> = restored
        .prepare("SELECT content_id FROM knowledge_versions ORDER BY version")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(references.len(), 3);
    assert_ne!(references[0], references[1]);
    assert_eq!(references[1], references[2]);
    assert_eq!(
        restored
            .query_row("SELECT count(*) FROM knowledge_contents", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        restored
            .query_row(
                "SELECT current_version FROM knowledge_documents",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        3
    );
    assert_eq!(
        restored
            .query_row(
                "SELECT count(*) FROM knowledge_import_previews",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    drop(restored);
    let mut actual_customers: Vec<_> = crate::storage::business_snapshot(target.path().into())
        .unwrap()
        .customers
        .into_iter()
        .map(|customer| customer.name)
        .collect();
    actual_customers.sort();
    assert_eq!(actual_customers, expected_customers);
    assert_eq!(
        fs::read_dir(target.path().join(ATTACHMENTS))
            .unwrap()
            .count(),
        0
    );
    backup::verify_backup(
        target.path(),
        &target
            .path()
            .join(backup::SAFETY_BACKUPS)
            .join(result.safety_backup_file_name),
    )
    .unwrap();
    assert_eq!(
        fs::read(source.path().join(DATABASE)).unwrap(),
        original_database
    );
    assert_eq!(fs::read(&archive).unwrap(), original_archive);
    assert!(leftovers(target.path()).is_empty());
}

#[test]
fn a_genuine_schema_five_archive_adds_answers_without_changing_saved_records() {
    let _serial = crate::storage::tests::gate_serial();
    let source = backup::tests::legacy_schema_five_data();
    let source_db = configured_connection(&source.path().join(DATABASE)).unwrap();
    assert_eq!(
        source_db
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        5
    );
    drop(source_db);
    let mut expected = business_tables(source.path());
    assert!(!expected.contains_key("knowledge_answers"));
    assert_eq!(expected["customers"].len(), 1);
    assert_eq!(expected["knowledge_versions"].len(), 3);
    assert_eq!(expected["knowledge_contents"].len(), 2);
    assert_eq!(expected["knowledge_content_pages"].len(), 3);
    // Schemas 6–15 only append empty answer, competitor report, lead, ops, page and chat
    // tables (14 drops the search tables again); all schema 5 rows must be identical.
    expected.insert("knowledge_answers".into(), vec![]);
    expected.insert("competitor_reports".into(), vec![]);
    expected.insert("lead_candidates".into(), vec![]);
    expected.insert("lead_evaluations".into(), vec![]);
    expected.insert("lead_reviews".into(), vec![]);
    expected.insert("lead_customer_links".into(), vec![]);
    expected.insert("lead_briefs".into(), vec![]);
    expected.insert("competitor_pages".into(), vec![]);
    expected.insert("chat_sessions".into(), vec![]);
    expected.insert("chat_messages".into(), vec![]);
    for table in amazon_ops_tables() {
        expected.insert(table.into(), vec![]);
    }
    let original_database = fs::read(source.path().join(DATABASE)).unwrap();
    let snapshot = tempfile::tempdir().unwrap();
    fs::write(snapshot.path().join(DATABASE), &original_database).unwrap();
    let copied = configured_connection(&snapshot.path().join(DATABASE)).unwrap();
    copied
        .execute_batch("DELETE FROM knowledge_import_previews; VACUUM;")
        .unwrap();
    drop(copied);
    let archive = source.path().join("genuine-schema5.tqbackup");
    database_archive(
        &archive,
        &fs::read(snapshot.path().join(DATABASE)).unwrap(),
        5,
        |manifest| {
            manifest["counts"]["knowledgeDocuments"] = 1.into();
        },
    );
    let original_archive = fs::read(&archive).unwrap();
    let target = backup::tests::synthetic_data();
    let target_answers = crate::catalog::answers::list_answers(target.path().into()).unwrap();
    assert_eq!(target_answers.len(), 1);
    let target_answer_json = serde_json::to_value(target_answers).unwrap();
    let original_target = fs::read(target.path().join(DATABASE)).unwrap();
    let original_target_tables = business_tables(target.path());
    let runtime = RestoreRuntime::default();
    assert_eq!(
        backup::verify_backup(target.path(), &archive)
            .unwrap()
            .schema_version,
        5
    );
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    assert_eq!(prepared.backup.schema_version, 5);
    assert_eq!(prepared.backup.counts.orders, 0);
    assert_eq!(prepared.current.orders, 1);
    assert_eq!(prepared.target_schema_version, SCHEMA_VERSION);
    assert_eq!(
        fs::read(target.path().join(DATABASE)).unwrap(),
        original_target
    );
    assert!(!target.path().join(backup::SAFETY_BACKUPS).exists());
    let staged = fs::read_dir(target.path().join(RESTORE_STAGING))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(business_tables(&staged), expected);
    let result = runtime
        .confirm_restore(target.path(), &prepared.token)
        .unwrap();
    assert_eq!(business_tables(target.path()), expected);
    assert!(crate::catalog::answers::list_answers(target.path().into())
        .unwrap()
        .is_empty());
    assert_eq!(
        crate::storage::business_snapshot(target.path().into())
            .unwrap()
            .customers[0]
            .name,
        "Synthetic buyer"
    );
    for _ in 0..2 {
        assert_eq!(
            initialize(target.path().into()).unwrap().schema_version,
            SCHEMA_VERSION
        );
        assert_eq!(business_tables(target.path()), expected);
    }
    let safety = target
        .path()
        .join(backup::SAFETY_BACKUPS)
        .join(result.safety_backup_file_name);
    let extracted = target.path().join(RESTORE_STAGING).join(unique_id());
    backup::verify_and_extract(target.path(), &safety, &extracted).unwrap();
    assert_eq!(business_tables(&extracted), original_target_tables);
    assert_eq!(
        serde_json::to_value(crate::catalog::answers::list_answers(extracted.clone()).unwrap())
            .unwrap(),
        target_answer_json
    );
    drop(StagingDir(extracted));
    assert_eq!(
        fs::read(source.path().join(DATABASE)).unwrap(),
        original_database
    );
    assert_eq!(fs::read(&archive).unwrap(), original_archive);
    assert!(leftovers(target.path()).is_empty());
}

#[test]
fn rejected_archives_leave_no_token_staging_safety_backup_or_current_mutation() {
    let _serial = crate::storage::tests::gate_serial();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    for case in [
        "schema",
        "zero",
        "product",
        "metadata",
        "corrupt",
        "checksum",
        "format",
        "migration",
        "extra",
        "missing",
        "traversal",
        "truncated",
    ] {
        let source = named_data("Archived buyer");
        let db = configured_connection(&source.path().join(DATABASE)).unwrap();
        let version = match case {
            "schema" => SCHEMA_VERSION + 1,
            "zero" => 0,
            "migration" => 2,
            _ => SCHEMA_VERSION,
        };
        db.pragma_update(None, "user_version", version).unwrap();
        if case == "product" {
            db.execute(
                "UPDATE app_metadata SET value='Other' WHERE key='product'",
                [],
            )
            .unwrap();
        }
        if case == "metadata" {
            db.execute("DROP TABLE app_metadata", []).unwrap();
        }
        drop(db);
        let mut bytes = fs::read(source.path().join(DATABASE)).unwrap();
        if case == "corrupt" {
            bytes[..16].copy_from_slice(b"Not a SQLite DB!");
        }
        let archive = source.path().join("invalid.tqbackup");
        database_archive(&archive, &bytes, version, |manifest| {
            if case == "checksum" {
                manifest["files"][0]["sha256"] = "0".repeat(64).into();
            }
            if case == "format" {
                manifest["formatVersion"] = 2.into();
            }
        });
        if matches!(case, "extra" | "missing" | "traversal") {
            use std::io::Read;
            let mut zip = zip::ZipArchive::new(File::open(&archive).unwrap()).unwrap();
            let mut entries = Vec::new();
            for index in 0..zip.len() {
                let mut entry = zip.by_index(index).unwrap();
                let mut content = Vec::new();
                entry.read_to_end(&mut content).unwrap();
                entries.push((entry.name().unwrap().into_owned(), content));
            }
            drop(zip);
            match case {
                "extra" => entries.push(("attachments/unlisted.txt".into(), b"extra".to_vec())),
                "missing" => {
                    entries.pop();
                }
                "traversal" => entries[1].0 = "../escape.sqlite3".into(),
                _ => unreachable!(),
            }
            write_zip(&archive, &entries);
        }
        if case == "truncated" {
            let bytes = fs::read(&archive).unwrap();
            fs::write(&archive, &bytes[..bytes.len() / 2]).unwrap();
        }
        let original_archive = fs::read(&archive).unwrap();
        assert!(
            runtime.prepare_restore(target.path(), &archive).is_err(),
            "{case}"
        );
        assert_eq!(
            fs::read(target.path().join(DATABASE)).unwrap(),
            original,
            "{case}"
        );
        assert_eq!(
            fs::read(target.path().join("attachments/owner.txt")).unwrap(),
            b"Original buyer"
        );
        assert_eq!(fs::read(&archive).unwrap(), original_archive, "{case}");
        assert!(
            !target.path().join(backup::SAFETY_BACKUPS).exists(),
            "{case}"
        );
        assert!(leftovers(target.path()).is_empty(), "{case}");
        assert!(runtime.pending.lock().unwrap().is_empty());
    }
}

#[test]
fn startup_recovers_every_partial_rename_and_preserves_true_orphan_originals() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    for phase in 0..=5 {
        let target = named_data("Original buyer");
        let original = fs::read(target.path().join(DATABASE)).unwrap();
        let id = unique_id();
        let previous = target.path().join(RESTORE_PREVIOUS).join(&id);
        let staged = target.path().join(RESTORE_STAGING).join(&id);
        fs::create_dir_all(&previous).unwrap();
        fs::create_dir_all(staged.join(ATTACHMENTS)).unwrap();
        fs::copy(source.path().join(DATABASE), staged.join(DATABASE)).unwrap();
        fs::copy(
            source.path().join("attachments/owner.txt"),
            staged.join("attachments/owner.txt"),
        )
        .unwrap();
        write_journal(target.path(), &id, JournalState::Swapping).unwrap();
        if phase >= 1 {
            fs::rename(target.path().join(DATABASE), previous.join(DATABASE)).unwrap();
        }
        if phase >= 2 {
            fs::rename(target.path().join(ATTACHMENTS), previous.join(ATTACHMENTS)).unwrap();
        }
        if phase >= 3 {
            fs::rename(staged.join(DATABASE), target.path().join(DATABASE)).unwrap();
        }
        if phase >= 4 {
            fs::rename(staged.join(ATTACHMENTS), target.path().join(ATTACHMENTS)).unwrap();
        }
        if phase == 5 {
            write_journal(target.path(), &id, JournalState::Committed).unwrap();
        }
        fs::write(
            target.path().join(format!("{JOURNAL}.tmp")),
            b"unfinished write",
        )
        .unwrap();
        let status = initialize(target.path().into()).unwrap();
        if phase < 5 {
            assert!(status.interrupted_restore);
            assert_eq!(
                fs::read(target.path().join(DATABASE)).unwrap(),
                original,
                "phase {phase}"
            );
        }
        let expected = if phase == 5 {
            b"Archived buyer".as_slice()
        } else {
            b"Original buyer".as_slice()
        };
        assert_eq!(
            fs::read(target.path().join("attachments/owner.txt")).unwrap(),
            expected,
            "phase {phase}"
        );
        assert!(leftovers(target.path()).is_empty(), "phase {phase}");
        assert!(!target.path().join(format!("{JOURNAL}.tmp")).exists());
    }
    let target = tempfile::tempdir().unwrap();
    initialize_database(target.path()).unwrap();
    for path in [RESTORE_STAGING, backup::BACKUP_STAGING] {
        fs::create_dir_all(target.path().join(path).join(unique_id())).unwrap();
    }
    let original = target
        .path()
        .join(RESTORE_PREVIOUS)
        .join(unique_id())
        .join("keep.bin");
    fs::create_dir_all(original.parent().unwrap()).unwrap();
    fs::write(&original, b"orphan originals").unwrap();
    initialize(target.path().into()).unwrap();
    assert!(!target.path().join(RESTORE_STAGING).exists());
    assert!(!target.path().join(backup::BACKUP_STAGING).exists());
    assert_eq!(fs::read(original).unwrap(), b"orphan originals");
    assert!(has_restore_previous(target.path()));
    for bytes in [b"{truncated".as_slice(), b"not json".as_slice()] {
        fs::write(target.path().join(JOURNAL), bytes).unwrap();
        let original = fs::read(target.path().join(DATABASE)).unwrap();
        assert!(initialize(target.path().into()).is_err());
        assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
        assert_eq!(fs::read(target.path().join(JOURNAL)).unwrap(), bytes);
    }
}

#[cfg(unix)]
#[test]
fn a_real_rollback_permission_failure_keeps_originals_for_the_next_startup() {
    use std::os::unix::fs::PermissionsExt;
    let _serial = crate::storage::tests::gate_serial();
    let _restart = RestartState;
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    struct PermissionsGuard(PathBuf, fs::Permissions);
    impl Drop for PermissionsGuard {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, self.1.clone());
        }
    }
    let permissions = fs::metadata(target.path()).unwrap().permissions();
    let _permissions = PermissionsGuard(target.path().into(), permissions.clone());
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    let error = runtime
        .confirm_with(target.path(), &prepared.token, &|step| {
            if step == Step::MovedIn {
                fs::set_permissions(target.path(), fs::Permissions::from_mode(0o555)).unwrap();
                Err("simulated swap failure before actual rollback I/O".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert!(
        error.contains("回滚未完成") && error.contains("恢复前-"),
        "{error}"
    );
    assert!(crate::storage::shared_access().is_err());
    let journal: Journal =
        serde_json::from_slice(&fs::read(target.path().join(JOURNAL)).unwrap()).unwrap();
    assert!(journal.state == JournalState::Swapping);
    assert_eq!(
        fs::read(
            target
                .path()
                .join(RESTORE_PREVIOUS)
                .join(&journal.id)
                .join(DATABASE)
        )
        .unwrap(),
        original
    );
    fs::set_permissions(target.path(), permissions).unwrap();
    crate::storage::NEEDS_RESTART.store(false, Ordering::Relaxed);
    assert!(
        initialize(target.path().into())
            .unwrap()
            .interrupted_restore
    );
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert_eq!(
        fs::read(target.path().join("attachments/owner.txt")).unwrap(),
        b"Original buyer"
    );
    assert!(leftovers(target.path()).is_empty());
}

#[cfg(unix)]
#[test]
fn recovery_and_explicit_cleanup_never_follow_a_previous_directory_link() {
    let _serial = crate::storage::tests::gate_serial();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("keep.bin"), b"outside must remain").unwrap();
    std::os::unix::fs::symlink(outside.path(), target.path().join(RESTORE_PREVIOUS)).unwrap();
    assert!(has_restore_previous(target.path()));
    assert!(cleanup_restore_previous(target.path()).is_err());
    write_journal(target.path(), &unique_id(), JournalState::Swapping).unwrap();
    assert!(initialize(target.path().into()).is_err());
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert_eq!(
        fs::read(outside.path().join("keep.bin")).unwrap(),
        b"outside must remain"
    );
    assert!(target.path().join(JOURNAL).exists());
}

#[cfg(unix)]
#[test]
fn failed_explicit_cleanup_keeps_the_retained_originals_visible() {
    use std::os::unix::fs::PermissionsExt;
    let _serial = crate::storage::tests::gate_serial();
    let target = named_data("Original buyer");
    let previous = target.path().join(RESTORE_PREVIOUS).join(unique_id());
    fs::create_dir_all(&previous).unwrap();
    fs::write(previous.join("keep.bin"), b"retained originals").unwrap();
    let permissions = fs::metadata(&previous).unwrap().permissions();
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o555)).unwrap();
    let result = cleanup_restore_previous(target.path());
    fs::set_permissions(&previous, permissions).unwrap();
    assert!(result.is_err());
    assert!(has_restore_previous(target.path()));
    assert_eq!(
        fs::read(previous.join("keep.bin")).unwrap(),
        b"retained originals"
    );
    cleanup_restore_previous(target.path()).unwrap();
    assert!(!has_restore_previous(target.path()));
}

#[test]
fn preparation_lifetime_starts_after_archive_verification_finishes() {
    let _serial = crate::storage::tests::gate_serial();
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let runtime = RestoreRuntime::default();
    let clock_calls = std::sync::atomic::AtomicUsize::new(0);
    let prepared = runtime
        .prepare_with_clock(target.path(), &archive, &|| {
            if clock_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                Instant::now() - Duration::from_secs(901)
            } else {
                Instant::now()
            }
        })
        .unwrap();
    runtime
        .confirm_restore(target.path(), &prepared.token)
        .expect("verification time does not consume the token's fifteen minutes");
}

#[cfg(unix)]
struct UnixPermissionsGuard(PathBuf, fs::Permissions);

#[cfg(unix)]
impl UnixPermissionsGuard {
    fn set(path: &Path, mode: u32) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let original = fs::metadata(path).unwrap().permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        Self(path.to_path_buf(), original)
    }
}

#[cfg(unix)]
impl Drop for UnixPermissionsGuard {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, self.1.clone());
    }
}

#[cfg(unix)]
#[test]
fn an_unsearchable_original_directory_never_counts_as_a_successful_rollback() {
    let _serial = crate::storage::tests::gate_serial();
    let _restart = RestartState;
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let runtime = RestoreRuntime::default();
    let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
    let permissions = Mutex::new(None);
    let error = runtime
        .confirm_with(target.path(), &prepared.token, &|step| {
            if step == Step::MovedIn {
                permissions
                    .lock()
                    .unwrap()
                    .replace(UnixPermissionsGuard::set(
                        &target.path().join(RESTORE_PREVIOUS),
                        0o000,
                    ));
                Err("simulated swap failure before inaccessible-original rollback".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert!(
        error.contains("回滚未完成") && error.contains("恢复前-"),
        "{error}"
    );
    assert!(!error.contains("已保留原有数据"), "{error}");
    assert!(crate::storage::shared_access().is_err());
    let journal: Journal =
        serde_json::from_slice(&fs::read(target.path().join(JOURNAL)).unwrap()).unwrap();
    assert!(journal.state == JournalState::Swapping);
    drop(permissions);
    assert_eq!(
        fs::read(
            target
                .path()
                .join(RESTORE_PREVIOUS)
                .join(&journal.id)
                .join(DATABASE)
        )
        .unwrap(),
        original
    );
    crate::storage::NEEDS_RESTART.store(false, Ordering::Relaxed);
    assert!(
        initialize(target.path().into())
            .unwrap()
            .interrupted_restore
    );
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert_eq!(
        fs::read(target.path().join("attachments/owner.txt")).unwrap(),
        b"Original buyer"
    );
    assert!(leftovers(target.path()).is_empty());
}

#[cfg(unix)]
#[test]
fn journal_cleanup_failure_blocks_access_after_commit_or_rollback() {
    let _serial = crate::storage::tests::gate_serial();
    let _restart = RestartState;
    let source = named_data("Archived buyer");
    let output = tempfile::tempdir().unwrap();
    let archive = output.path().join("source.tqbackup");
    backup::create_backup(source.path(), &archive).unwrap();
    for committed in [false, true] {
        let target = named_data("Original buyer");
        let original = fs::read(target.path().join(DATABASE)).unwrap();
        let runtime = RestoreRuntime::default();
        let prepared = runtime.prepare_restore(target.path(), &archive).unwrap();
        let permissions = Mutex::new(None);
        let fail_at = if committed {
            Step::CommittedJournalInstalled
        } else {
            Step::SwappingJournalInstalled
        };
        let error = runtime
            .confirm_with(target.path(), &prepared.token, &|step| {
                if step == fail_at {
                    permissions
                        .lock()
                        .unwrap()
                        .replace(UnixPermissionsGuard::set(target.path(), 0o555));
                    if !committed {
                        return Err("simulated journal sync failure before rollback".into());
                    }
                }
                Ok(())
            })
            .expect_err("an installed recovery journal must be removed before access resumes");
        assert!(
            error.contains("日志") && error.contains("重启") && error.contains("恢复前-"),
            "{error}"
        );
        assert!(crate::storage::shared_access().is_err());
        let journal: Journal =
            serde_json::from_slice(&fs::read(target.path().join(JOURNAL)).unwrap()).unwrap();
        assert!(
            journal.state
                == if committed {
                    JournalState::Committed
                } else {
                    JournalState::Swapping
                }
        );
        if committed {
            assert_eq!(
                fs::read(
                    target
                        .path()
                        .join(RESTORE_PREVIOUS)
                        .join(&journal.id)
                        .join(DATABASE)
                )
                .unwrap(),
                original
            );
        } else {
            assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
        }
        drop(permissions);
        crate::storage::NEEDS_RESTART.store(false, Ordering::Relaxed);
        initialize(target.path().into()).unwrap();
        let expected = if committed {
            b"Archived buyer".as_slice()
        } else {
            b"Original buyer".as_slice()
        };
        assert_eq!(
            fs::read(target.path().join("attachments/owner.txt")).unwrap(),
            expected
        );
        assert!(leftovers(target.path()).is_empty());
    }
}

#[cfg(unix)]
#[test]
fn journal_cleanup_failure_during_startup_never_reports_the_workspace_ready() {
    let _serial = crate::storage::tests::gate_serial();
    let _restart = RestartState;
    let target = named_data("Original buyer");
    let original = fs::read(target.path().join(DATABASE)).unwrap();
    let id = unique_id();
    write_journal(target.path(), &id, JournalState::Swapping).unwrap();
    let original_journal = fs::read(target.path().join(JOURNAL)).unwrap();
    let permissions = UnixPermissionsGuard::set(target.path(), 0o555);
    let result = initialize(target.path().into());
    assert!(
        result.is_err(),
        "startup cannot leave a live swapping journal and report ready"
    );
    assert!(crate::storage::shared_access().is_err());
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert_eq!(
        fs::read(target.path().join(JOURNAL)).unwrap(),
        original_journal
    );
    drop(permissions);
    crate::storage::NEEDS_RESTART.store(false, Ordering::Relaxed);
    assert!(
        initialize(target.path().into())
            .unwrap()
            .interrupted_restore
    );
    assert_eq!(fs::read(target.path().join(DATABASE)).unwrap(), original);
    assert!(leftovers(target.path()).is_empty());
}
