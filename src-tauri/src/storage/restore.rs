//! Whole-data replacement with a recovery journal (docs/backup-restore.md sections 4.3–4.5).
//! Loading a database file (#75) uses it now; restoring a `.tqbackup` (#82) reuses it.

use super::{
    backup, configured_connection, exclusive_access, initialize, initialize_database, unique_id,
    StagingDir, ATTACHMENTS, DATABASE, SCHEMA_VERSION,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

pub(super) const RESTORE_STAGING: &str = ".restore-staging";
const RESTORE_PREVIOUS: &str = ".restore-previous";
const JOURNAL: &str = "restore-journal.json";

/// Set once a startup recovery rolled back an unfinished replacement in this process.
pub(super) static ROLLED_BACK: AtomicBool = AtomicBool::new(false);
static CLEANED_DIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

#[derive(Serialize, Deserialize)]
struct Journal {
    id: String,
    state: JournalState,
    previous: String,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum JournalState {
    Swapping,
    Committed,
}

/// Points after which tests inject a failure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    MovedAside,
    MovedIn,
    Opened,
}

pub(super) type Fault<'a> = &'a dyn Fn(Step) -> Result<(), String>;

/// Handles what an interrupted replacement left behind, before any connection opens (section 4.5).
/// Serialized: every connection opens through here, so a rollback never runs twice at once or
/// under an open connection.
pub(super) fn recover(data_dir: &Path) -> Result<(), String> {
    let mut cleaned = CLEANED_DIRS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    match fs::read(data_dir.join(JOURNAL)) {
        Ok(bytes) => {
            let journal: Journal = serde_json::from_slice(&bytes)
                .map_err(|_| "恢复日志无法读取，已停止打开数据，请联系维护者处理。".to_string())?;
            if journal.state == JournalState::Swapping {
                roll_back(data_dir, &journal.id)
                    .map_err(|error| format!("无法回滚上次未完成的替换：{error}"))?;
                ROLLED_BACK.store(true, Ordering::Relaxed);
            }
            finish(data_dir, &journal.id);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("无法读取恢复日志：{error}")),
    }
    // Staging folders are only removed once per process, so they never vanish under a running load.
    if !cleaned.iter().any(|dir| dir == data_dir) {
        let _ = fs::remove_dir_all(data_dir.join(RESTORE_STAGING));
        let _ = fs::remove_dir_all(data_dir.join(backup::BACKUP_STAGING));
        cleaned.push(data_dir.to_path_buf());
    }
    Ok(())
}

/// Replaces local data with a validated copy of a user-selected database file. The file is opened
/// read-only and copied once. Returns the file name of the safety backup in `safety-backups/`.
pub fn import_database(data_dir: PathBuf, source: &Path) -> Result<String, String> {
    import_with(data_dir, source, &|_| Ok(()))
}

pub(super) fn import_with(
    data_dir: PathBuf,
    source: &Path,
    fault: Fault<'_>,
) -> Result<String, String> {
    // Never replace a path that we promised to treat only as an input file. This also
    // excludes staging files that startup cleanup may remove and symlink aliases.
    let source =
        fs::canonicalize(source).map_err(|_| "无法读取所选文件。本机数据未改动。".to_string())?;
    if data_dir
        .canonicalize()
        .is_ok_and(|directory| source.starts_with(directory))
    {
        return Err("请选择应用数据目录之外的数据库副本。本机数据未改动。".into());
    }
    {
        // Recovery must not run while another load holds the exclusive gate mid-swap.
        let _access = super::shared_access()?;
        initialize(data_dir.clone())?;
    }
    let id = unique_id();
    let staging = StagingDir(data_dir.join(RESTORE_STAGING).join(&id));
    stage_database(&source, &staging.0).map_err(|error| format!("{error}本机数据未改动。"))?;

    let _exclusive = exclusive_access()?;
    let safety = backup::write_safety_backup(&data_dir)
        .map_err(|error| format!("无法生成恢复前安全备份：{error}。本机数据未改动。"))?;
    let safety_name = safety
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    replace_with(&data_dir, &staging.0, &id, fault)
        .map_err(|error| format!("加载失败：{error}。安全备份为 {safety_name}。"))?;
    ROLLED_BACK.store(false, Ordering::Relaxed);
    Ok(safety_name)
}

/// Validates the selected file and prepares a migrated copy plus an empty `attachments/`.
fn stage_database(source: &Path, staging: &Path) -> Result<(), String> {
    // The selected file may sit in a shared folder: SQLite only ever opens a local copy, so it
    // never creates journal or WAL sidecars next to the source (AGENTS.md data boundary).
    for suffix in ["-journal", "-wal"] {
        let mut sidecar = source.as_os_str().to_os_string();
        sidecar.push(suffix);
        if Path::new(&sidecar).exists() {
            return Err(
                "所选文件旁有未完成的写入记录，请先在对方电脑完全退出 TradeQuill 后重新复制。"
                    .into(),
            );
        }
    }
    fs::create_dir_all(staging).map_err(|error| error.to_string())?;
    let copy = staging.join("selected.sqlite3");
    io::copy(
        &mut File::open(source).map_err(|_| "无法读取所选文件。".to_string())?,
        &mut File::create(&copy).map_err(|error| error.to_string())?,
    )
    .map_err(|_| "无法读取所选文件。".to_string())?;
    let source = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| "无法读取所选文件。".to_string())?;
    let integrity: Option<String> = source
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .ok();
    if integrity.as_deref() != Some("ok") {
        return Err("所选文件不是完整的数据库，可能已损坏或还在同步中，请稍后重试。".into());
    }
    let product: Option<String> = source
        .query_row(
            "SELECT value FROM app_metadata WHERE key = 'product'",
            [],
            |row| row.get(0),
        )
        .optional()
        .unwrap_or(None);
    if product.as_deref() != Some("TradeQuill") {
        return Err("所选文件不是 TradeQuill 数据库。".into());
    }
    let version: i64 = source
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| error.to_string())?;
    if version > SCHEMA_VERSION {
        return Err("所选数据库由更新版本的 TradeQuill 创建，请升级应用后再加载。".into());
    }
    source
        .execute("VACUUM INTO ?1", [staging.join(DATABASE).to_string_lossy()])
        .map_err(|error| format!("无法复制所选数据库：{error}。"))?;
    drop(source);
    let _ = fs::remove_file(&copy);
    initialize_database(staging).map_err(|_| "所选数据库无法升级到当前版本。".to_string())?;
    let staged =
        configured_connection(&staging.join(DATABASE)).map_err(|error| error.to_string())?;
    backup::check_clean(&staged).map_err(|error| format!("所选数据库{error}"))?;
    Ok(())
}

/// Swaps the staged database and attachments into place. Caller holds the exclusive gate.
fn replace_with(data_dir: &Path, staged: &Path, id: &str, fault: Fault<'_>) -> Result<(), String> {
    if data_dir.join(format!("{DATABASE}-journal")).exists() {
        return Err("本机数据库有未完成的写入，请重启应用后重试".into());
    }
    // Journal first, so a crash right after it leaves nothing that no journal points to.
    write_journal(data_dir, id, JournalState::Swapping)
        .map_err(|error| format!("无法写入恢复日志：{error}"))?;
    let previous = data_dir.join(RESTORE_PREVIOUS).join(id);

    let swap = || -> Result<(), String> {
        let io = |error: io::Error| error.to_string();
        fs::create_dir_all(&previous).map_err(io)?;
        for name in [DATABASE, ATTACHMENTS] {
            if data_dir.join(name).exists() {
                fs::rename(data_dir.join(name), previous.join(name)).map_err(io)?;
            }
        }
        fault(Step::MovedAside)?;
        for name in [DATABASE, ATTACHMENTS] {
            fs::rename(staged.join(name), data_dir.join(name)).map_err(io)?;
        }
        fault(Step::MovedIn)?;
        initialize_database(data_dir)?;
        let opened = configured_connection(&data_dir.join(DATABASE)).map_err(|e| e.to_string())?;
        let integrity: String = opened
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .map_err(|error| error.to_string())?;
        drop(opened);
        if integrity != "ok" {
            return Err("替换后的数据库完整性检查未通过".into());
        }
        fault(Step::Opened)?;
        write_journal(data_dir, id, JournalState::Committed).map_err(io)
    };
    match swap() {
        Ok(()) => {
            finish(data_dir, id);
            Ok(())
        }
        Err(error) => {
            roll_back(data_dir, id).map_err(|rollback| {
                // The journal stays; block every command so the next start rolls back first.
                super::block_until_restart();
                format!(
                    "{error}；回滚未完成（{rollback}），请重启应用，启动时会再次尝试恢复原有数据"
                )
            })?;
            finish(data_dir, id);
            Err(format!("{error}。已保留原有数据"))
        }
    }
}

/// Moves everything saved under `.restore-previous/<id>/` back into place.
fn roll_back(data_dir: &Path, id: &str) -> io::Result<()> {
    let previous = data_dir.join(RESTORE_PREVIOUS).join(id);
    for name in [DATABASE, ATTACHMENTS] {
        let saved = previous.join(name);
        if fs::symlink_metadata(&saved).is_ok() {
            remove_path(&data_dir.join(name))?;
            fs::rename(saved, data_dir.join(name))?;
        }
    }
    // A journal left here belongs to the replacement database and must not touch the original.
    remove_path(&data_dir.join(format!("{DATABASE}-journal")))
}

/// Best-effort cleanup once a replacement committed or rolled back.
fn finish(data_dir: &Path, id: &str) {
    let _ = fs::remove_dir_all(data_dir.join(RESTORE_PREVIOUS).join(id));
    let _ = fs::remove_dir(data_dir.join(RESTORE_PREVIOUS));
    let _ = fs::remove_dir_all(data_dir.join(RESTORE_STAGING).join(id));
    let _ = fs::remove_dir(data_dir.join(RESTORE_STAGING));
    let _ = fs::remove_file(data_dir.join(JOURNAL));
}

fn remove_path(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Writes the journal through a synced temporary file and an atomic rename.
fn write_journal(data_dir: &Path, id: &str, state: JournalState) -> io::Result<()> {
    let journal = Journal {
        id: id.into(),
        state,
        previous: format!("{RESTORE_PREVIOUS}/{id}"),
    };
    let temporary = data_dir.join(format!("{JOURNAL}.tmp"));
    let mut file = File::create(&temporary)?;
    file.write_all(&serde_json::to_vec(&journal)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, data_dir.join(JOURNAL))?;
    #[cfg(unix)]
    File::open(data_dir)?.sync_all()?;
    Ok(())
}

/// Recreates the state after section 4.4 step 3 (or step 5 when `committed`) as if the process had
/// been killed there: replacement data in place, original data under `.restore-previous/`.
#[cfg(test)]
pub(super) fn simulate_killed_swap(data_dir: &Path, replacement_db: &Path, committed: bool) {
    let id = unique_id();
    let previous = data_dir.join(RESTORE_PREVIOUS).join(&id);
    fs::create_dir_all(&previous).unwrap();
    write_journal(data_dir, &id, JournalState::Swapping).unwrap();
    fs::rename(data_dir.join(DATABASE), previous.join(DATABASE)).unwrap();
    fs::rename(data_dir.join(ATTACHMENTS), previous.join(ATTACHMENTS)).unwrap();
    fs::copy(replacement_db, data_dir.join(DATABASE)).unwrap();
    fs::create_dir_all(data_dir.join(ATTACHMENTS)).unwrap();
    if committed {
        write_journal(data_dir, &id, JournalState::Committed).unwrap();
    }
}

/// State when the process was killed after the database was moved aside but before the
/// attachments were, with a stray journal of the replacement database.
#[cfg(test)]
pub(super) fn simulate_killed_after_database_moved(data_dir: &Path) {
    let id = unique_id();
    let previous = data_dir.join(RESTORE_PREVIOUS).join(&id);
    write_journal(data_dir, &id, JournalState::Swapping).unwrap();
    fs::create_dir_all(&previous).unwrap();
    fs::rename(data_dir.join(DATABASE), previous.join(DATABASE)).unwrap();
    fs::write(data_dir.join(format!("{DATABASE}-journal")), b"stray").unwrap();
}

#[cfg(test)]
pub(super) fn leftovers(data_dir: &Path) -> Vec<&'static str> {
    [
        JOURNAL,
        RESTORE_PREVIOUS,
        RESTORE_STAGING,
        backup::BACKUP_STAGING,
    ]
    .into_iter()
    .filter(|name| data_dir.join(name).exists())
    .collect()
}
