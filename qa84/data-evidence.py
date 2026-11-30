"""Disposable synthetic QA data operations; no application IPC or origin rewriting."""
from pathlib import Path, PurePosixPath
from contextlib import closing
import argparse
from datetime import datetime, timedelta, timezone
import hashlib
import json
import os
import sqlite3
import tempfile
import zipfile

PREVIEW_MARKER = b"QA84_SYNTHETIC_PENDING_PREVIEW_MUST_NOT_BE_BACKED_UP"
DELETED_MARKER = b"QA84_SYNTHETIC_DELETED_BYTES_MUST_NOT_BE_BACKED_UP_9de1"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def quote(name):
    return '"' + name.replace('"', '""') + '"'


def encoded(value):
    if isinstance(value, bytes):
        return {"blobSha256": sha(value), "bytes": len(value)}
    return value


def rows_hash(rows):
    canonical = sorted(json.dumps([encoded(v) for v in row], ensure_ascii=False, separators=(",", ":")) for row in rows)
    return sha("\n".join(canonical).encode())


def fingerprint(root, projection=False):
    result = {"tables": {}, "attachments": {}}
    with closing(sqlite3.connect((root / "tradequill.sqlite3").as_uri() + "?mode=ro", uri=True)) as db:
        result["schemaVersion"] = db.execute("PRAGMA user_version").fetchone()[0]
        result["integrity"] = db.execute("PRAGMA integrity_check").fetchall()
        result["foreignKeys"] = db.execute("PRAGMA foreign_key_check").fetchall()
        result["healthy"] = result["integrity"] == [("ok",)] and not result["foreignKeys"]
        tables = [r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")]
        for table in tables:
            cursor = db.execute("SELECT * FROM " + quote(table))
            columns = [c[0] for c in cursor.description]
            rows = [] if projection and table == "knowledge_import_previews" else cursor.fetchall()
            result["tables"][table] = {"columns": columns, "rows": len(rows), "sha256": rows_hash(rows)}
    for path in sorted((root / "attachments").rglob("*")):
        if path.is_symlink():
            raise ValueError("Synthetic attachments must not be symlinks")
        if path.is_file():
            result["attachments"][path.relative_to(root / "attachments").as_posix()] = {"bytes": path.stat().st_size, "sha256": sha(path.read_bytes())}
    return result


def extract_valid_archive(path, target):
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        if len(names) != len(set(names)):
            raise ValueError("Duplicate archive entry")
        manifest = json.loads(archive.read("manifest.json"))
        expected = {f["path"]: f for f in manifest["files"]}
        if set(names) != set(expected) | {"manifest.json"}:
            raise ValueError("Archive entry set mismatch")
        for name in names:
            pure = PurePosixPath(name)
            if pure.is_absolute() or ".." in pure.parts or "\\" in name or ":" in name:
                raise ValueError("Unsafe archive entry")
            data = archive.read(name)
            if name in expected and (len(data) != expected[name]["size"] or sha(data) != expected[name]["sha256"]):
                raise ValueError("Archive entry hash mismatch")
            out = target / ("tradequill.sqlite3" if name == "data/tradequill.sqlite3" else name)
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_bytes(data)
    return manifest


def archive_evidence(path):
    with tempfile.TemporaryDirectory(prefix="qa84-inspect-", dir=os.environ.get("RUNNER_TEMP")) as scratch:
        root = Path(scratch)
        manifest = extract_valid_archive(path, root)
        database = (root / "tradequill.sqlite3").read_bytes()
        state = fingerprint(root)
        counts = {key: state["tables"].get(table, {}).get("rows", 0) for key, table in (("customers", "customers"), ("orders", "orders"), ("knowledgeDocuments", "knowledge_documents"))}
        if manifest["counts"] != counts or manifest["schemaVersion"] != state["schemaVersion"] or not state["healthy"]:
            raise ValueError("Manifest counts/schema or database integrity mismatch")
        return {"fileName": path.name, "bytes": path.stat().st_size, "sha256": sha(path.read_bytes()), "manifest": manifest,
                "fingerprint": state, "excludedMarkersAbsent": PREVIEW_MARKER not in database and DELETED_MARKER not in database}


def owned_data(path, write=False):
    expected = os.environ.get("TQ84_DATA_DIR")
    task = os.environ.get("TQ84_TASK_ROOT")
    if not expected or not task or path.resolve() != Path(expected).resolve() or not (Path(task) / "owned-profile.json").is_file():
        raise ValueError("Operation requires this disposable runner's exact owned app-data directory")
    if write and os.environ.get("TQ84_APP_STOPPED") != "true":
        raise ValueError("Synthetic writes require the owned application to be stopped")


def prepare_backup_noise(root):
    owned_data(root, write=True)
    with closing(sqlite3.connect(root / "tradequill.sqlite3")) as db, db:
        db.execute("PRAGMA secure_delete=OFF")
        db.execute("INSERT INTO knowledge_import_previews(token,file_name,format,digest,file_bytes,pages_json,expires_at) VALUES(?,?,?,?,?,?,?)",
                   ("qa84-pending-preview", "qa84-preview.txt", "txt", sha(PREVIEW_MARKER), PREVIEW_MARKER, "[]", (datetime.now(timezone.utc) + timedelta(hours=1)).isoformat().replace("+00:00", "Z")))
        db.execute("CREATE TABLE qa84_deleted_probe(body BLOB)")
        db.execute("INSERT INTO qa84_deleted_probe VALUES(?)", (DELETED_MARKER * 100,))
        db.execute("DELETE FROM qa84_deleted_probe")
    return {"previewInserted": True, "deletedMarkerPresentInLiveFile": DELETED_MARKER in (root / "tradequill.sqlite3").read_bytes()}


def mutate(root, delete_answer_drafts=False):
    owned_data(root, write=True)
    answer_count = None
    with closing(sqlite3.connect(root / "tradequill.sqlite3")) as db, db:
        content = db.execute("SELECT id,file_bytes FROM knowledge_contents ORDER BY id LIMIT 1").fetchone()
        changed_blob = b"QA84 altered synthetic BLOB"
        if content is None or content[1] == changed_blob:
            raise ValueError("Restore proof requires an existing BLOB with a real before/after byte change")
        if delete_answer_drafts:
            answer_count = db.execute("SELECT count(*) FROM knowledge_answers").fetchone()[0]
            if answer_count < 1:
                raise ValueError("Schema6 restore proof requires nonempty original answer drafts")
            db.execute("DELETE FROM knowledge_answers")
        customer_id, original_name = db.execute("SELECT id,name FROM customers ORDER BY id LIMIT 1").fetchone()
        db.execute("UPDATE customers SET name=?,notes=? WHERE id=?", ("QA84 Mutated Buyer", "Synthetic offline mutation before GUI restore", customer_id))
        changed = db.execute("UPDATE knowledge_contents SET file_bytes=? WHERE id=?", (changed_blob, content[0]))
        if changed.rowcount != 1:
            raise ValueError("Expected exactly one synthetic BLOB mutation")
    attachments = sorted(p for p in (root / "attachments").rglob("*") if p.is_file())
    if not attachments:
        raise ValueError("Expected seeded attachment")
    attachments[0].write_bytes(b"QA84 altered synthetic attachment")
    return {"originalName": original_name, "mutatedName": "QA84 Mutated Buyer", "customerId": customer_id, "deletedAnswerDrafts": answer_count,
            "blobSha256Before": sha(content[1]), "blobSha256After": sha(changed_blob)}


def schema5_preserved_on6(archive_path, current):
    """Permit only the documented new EMPTY answers table; compare all old data exactly."""
    with tempfile.TemporaryDirectory(prefix="qa84-upgrade6-", dir=os.environ.get("RUNNER_TEMP")) as scratch:
        root = Path(scratch)
        manifest = extract_valid_archive(archive_path, root)
        before = fingerprint(root)
        after = fingerprint(current)
        failures = []
        if manifest["schemaVersion"] != 5 or before["schemaVersion"] != 5 or after["schemaVersion"] != 6:
            failures.append("Expected genuine source5 and migrated target6")
        if not before["healthy"] or not after["healthy"]:
            failures.append("Source/target database integrity or foreign keys")
        for table, state in before["tables"].items():
            if state != after["tables"].get(table):
                failures.append("Original table changed or missing: " + table)
        added = set(after["tables"]) - set(before["tables"])
        if added != {"knowledge_answers"}:
            failures.append("Unexpected added tables: " + ",".join(sorted(added)))
        answers = after["tables"].get("knowledge_answers", {})
        expected_columns = ["id", "request_key", "payload_hash", "revision", "data", "created_at", "updated_at"]
        if answers.get("rows") != 0 or answers.get("columns") != expected_columns:
            failures.append("Only documented empty knowledge_answers layout is a valid new-table difference")
        if before["attachments"] != after["attachments"]:
            failures.append("Attachment paths/bytes changed")
        return {"sourceSchema": 5, "targetSchema": 6, "failures": failures, "sourceArchiveSha256": sha(archive_path.read_bytes()),
                "sourceTableCount": len(before["tables"]), "targetTableCount": len(after["tables"]), "newAnswerRows": answers.get("rows"), "targetHealthy": after["healthy"]}


def legacy_preserved(archive_path, current):
    with tempfile.TemporaryDirectory(prefix="qa84-legacy-", dir=os.environ.get("RUNNER_TEMP")) as scratch:
        root = Path(scratch)
        manifest = extract_valid_archive(archive_path, root)
        source_state = fingerprint(root)
        target_state = fingerprint(current)
        with closing(sqlite3.connect(root / "tradequill.sqlite3")) as old, closing(sqlite3.connect((current / "tradequill.sqlite3").as_uri() + "?mode=ro", uri=True)) as new:
            failures = []
            checked = []
            for (table,) in old.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name"):
                if table in ("sqlite_sequence", "knowledge_import_previews", "knowledge_versions", "knowledge_pages"):
                    continue
                old_cursor = old.execute("SELECT * FROM " + quote(table))
                columns = [c[0] for c in old_cursor.description]
                old_rows = old_cursor.fetchall()
                new_rows = new.execute("SELECT " + ",".join(map(quote, columns)) + " FROM " + quote(table)).fetchall()
                if rows_hash(old_rows) != rows_hash(new_rows):
                    failures.append(table)
                checked.append({"table": table, "rows": len(old_rows), "columns": columns})
            if manifest["schemaVersion"] in (3, 4):
                old_versions = old.execute("SELECT document_id,version,format,file_name,digest,file_bytes,created_at FROM knowledge_versions").fetchall()
                new_versions = new.execute("SELECT v.document_id,v.version,v.format,v.file_name,v.digest,c.file_bytes,v.created_at FROM knowledge_versions v JOIN knowledge_contents c ON c.id=v.content_id").fetchall()
                if rows_hash(old_versions) != rows_hash(new_versions):
                    failures.append("knowledge_versions including original BLOBs")
                old_pages = old.execute("SELECT document_id,version,page,text FROM knowledge_pages").fetchall()
                new_pages = new.execute("SELECT v.document_id,v.version,p.page,p.text FROM knowledge_versions v JOIN knowledge_content_pages p ON p.content_id=v.content_id").fetchall()
                if rows_hash(old_pages) != rows_hash(new_pages):
                    failures.append("knowledge_pages including historical parsed text")
            if new.execute("PRAGMA user_version").fetchone()[0] != 5:
                failures.append("target schema must be 5")
        if not target_state["healthy"]:
            failures.append("target integrity/foreign keys")
        if source_state["attachments"] != target_state["attachments"]:
            failures.append("attachment paths/bytes")
        return {"sourceSchema": manifest["schemaVersion"], "targetSchema": 5, "failures": failures, "checkedLegacyTables": checked,
                "targetHealthy": target_state["healthy"], "attachments": target_state["attachments"], "sourceArchiveSha256": sha(archive_path.read_bytes())}


parser = argparse.ArgumentParser()
parser.add_argument("operation", choices=["fingerprint", "archive", "noise", "mutate", "legacy", "upgrade-six"])
parser.add_argument("path", type=Path)
parser.add_argument("--archive", type=Path)
parser.add_argument("--projection", "--project-backup", dest="project_backup", action="store_true")
parser.add_argument("--delete-answer-drafts", action="store_true")
args = parser.parse_args()
path = args.path.resolve()
if args.operation != "archive":
    owned_data(path, write=args.operation in ("noise", "mutate"))
if args.operation == "fingerprint": result = fingerprint(path, args.project_backup)
elif args.operation == "archive": result = archive_evidence(path)
elif args.operation == "noise": result = prepare_backup_noise(path)
elif args.operation == "mutate": result = mutate(path, args.delete_answer_drafts)
elif args.operation == "upgrade-six": result = schema5_preserved_on6(args.archive.resolve(), path)
else: result = legacy_preserved(args.archive.resolve(), path)
print(json.dumps(result, ensure_ascii=False, indent=2))
