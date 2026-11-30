//! Whole-data replacement with a recovery journal (docs/backup-restore.md sections 4.3–4.5).
//! Loading a database file (#75) uses it now; restoring a `.tqbackup` (#82) reuses it.

use super::{
    backup, configured_connection, exclusive_access, initialize, initialize_database, unique_id,
    StagingDir, ATTACHMENTS, DATABASE, SCHEMA_VERSION,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

pub(super) const RESTORE_STAGING: &str = ".restore-staging";
const RESTORE_PREVIOUS: &str = ".restore-previous";
const JOURNAL: &str = "restore-journal.json";
const JOURNAL_TEMP: &str = "restore-journal.json.tmp";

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
    SwappingJournalInstalled,
    DatabaseMovedAside,
    MovedAside,
    DatabaseMovedIn,
    MovedIn,
    Opened,
    CommittedJournalInstalled,
}

pub(super) type Fault<'a> = &'a dyn Fn(Step) -> Result<(), String>;

/// In-memory preparations own their verified copy until confirmation, cancellation or expiry.
#[derive(Default)]
pub(crate) struct RestoreRuntime {
    pending: Mutex<HashMap<String, PendingRestore>>,
}

struct PendingRestore {
    data_dir: PathBuf,
    id: String,
    staging: StagingDir,
    expires_at: Instant,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RestorePreparation {
    pub(crate) token: String,
    pub(crate) backup: backup::Manifest,
    pub(crate) current: backup::Counts,
    pub(crate) target_schema_version: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RestoreResult {
    pub(crate) safety_backup_file_name: String,
}

impl RestoreRuntime {
    pub(crate) fn prepare_restore(
        &self,
        data_dir: &Path,
        source: &Path,
    ) -> Result<RestorePreparation, String> {
        self.prepare_with_clock(data_dir, source, &Instant::now)
    }

    #[cfg(test)]
    fn prepare_at(
        &self,
        data_dir: &Path,
        source: &Path,
        now: Instant,
    ) -> Result<RestorePreparation, String> {
        self.prepare_with_clock(data_dir, source, &|| now)
    }

    fn prepare_with_clock(
        &self,
        data_dir: &Path,
        source: &Path,
        clock: &dyn Fn() -> Instant,
    ) -> Result<RestorePreparation, String> {
        self.prune_expired(clock());
        let source = source
            .canonicalize()
            .map_err(|_| "无法读取所选备份。".to_string())?;
        fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
        let data_dir = data_dir.canonicalize().map_err(|error| error.to_string())?;
        // Reject app-owned ephemeral inputs before startup orphan cleanup can remove the source.
        for ephemeral in [RESTORE_STAGING, RESTORE_PREVIOUS, backup::BACKUP_STAGING] {
            if source.starts_with(data_dir.join(ephemeral)) {
                return Err("请选择暂存目录之外的备份文件。".into());
            }
        }
        {
            // Recovery runs before any preparation exists; archive work never holds the gate.
            let _access = super::shared_access()?;
            initialize(data_dir.clone())?;
        }
        let id = unique_id();
        let path = data_dir.join(RESTORE_STAGING).join(&id);
        let manifest = backup::verify_and_extract(&data_dir, &source, &path)?;
        let staging = StagingDir(path);
        let current = {
            let _access = super::shared_access()?;
            let db = configured_connection(&data_dir.join(DATABASE)).map_err(|e| e.to_string())?;
            let count = |table: &str| {
                db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .map_err(|error| error.to_string())
            };
            backup::Counts {
                customers: count("customers")?,
                orders: count("orders")?,
                knowledge_documents: count("knowledge_documents")?,
            }
        };
        let token = unique_id();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                token.clone(),
                PendingRestore {
                    data_dir,
                    id,
                    staging,
                    expires_at: clock() + Duration::from_secs(15 * 60),
                },
            );
        Ok(RestorePreparation {
            token,
            backup: manifest,
            current,
            target_schema_version: SCHEMA_VERSION,
        })
    }

    pub(crate) fn confirm_restore(
        &self,
        data_dir: &Path,
        token: &str,
    ) -> Result<RestoreResult, String> {
        self.confirm_with(data_dir, token, &|_| Ok(()))
    }

    fn confirm_with(
        &self,
        data_dir: &Path,
        token: &str,
        fault: Fault<'_>,
    ) -> Result<RestoreResult, String> {
        self.prune_expired(Instant::now());
        let data_dir = data_dir.canonicalize().map_err(|error| error.to_string())?;
        let pending = {
            let mut preparations = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            let pending = preparations
                .get(token)
                .ok_or("恢复确认已失效，请重新选择备份。")?;
            if pending.data_dir != data_dir {
                return Err("恢复确认不属于当前工作区。".into());
            }
            preparations
                .remove(token)
                .expect("preparation was checked under the same lock")
        };
        // Taking ownership before waiting makes cancel/reuse unable to remove an active copy.
        let _exclusive = exclusive_access()?;
        if Instant::now() >= pending.expires_at {
            return Err("恢复确认已过期，请重新选择备份。".into());
        }
        let safety = backup::write_safety_backup(&data_dir)
            .map_err(|error| format!("无法生成恢复前安全备份：{error}。本机数据未改动。"))?;
        let safety_backup_file_name = safety
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        replace_with(&data_dir, &pending.staging.0, &pending.id, fault).map_err(|error| {
            format!("恢复失败：{error}。安全备份为 {safety_backup_file_name}。")
        })?;
        ROLLED_BACK.store(false, Ordering::Relaxed);
        Ok(RestoreResult {
            safety_backup_file_name,
        })
    }

    pub(crate) fn cancel_restore(&self, token: &str) -> Result<(), String> {
        self.prune_expired(Instant::now());
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(token)
            .ok_or("恢复确认已失效，请重新选择备份。")?;
        // The token stays invalid even if cleanup fails, so a cancelled copy cannot be confirmed.
        match fs::remove_dir_all(&pending.staging.0) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "取消恢复时清理暂存副本失败：{error}。本机数据未改动；请关闭占用程序或检查目录权限后重启应用，以重试清理。"
            )),
        }
    }

    fn prune_expired(&self, now: Instant) {
        let expired = {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            let tokens: Vec<_> = pending
                .iter()
                .filter(|(_, item)| item.expires_at <= now)
                .map(|(token, _)| token.clone())
                .collect();
            tokens
                .into_iter()
                .filter_map(|token| pending.remove(&token))
                .collect::<Vec<_>>()
        };
        // Dropping a large directory never holds the token map lock or touches active confirms.
        drop(expired);
    }
}

/// Handles what an interrupted replacement left behind, before any connection opens (section 4.5).
/// Serialized: every connection opens through here, so a rollback never runs twice at once or
/// under an open connection.
pub(super) fn recover(data_dir: &Path) -> Result<(), String> {
    let identity = data_dir
        .canonicalize()
        .map_err(|error| format!("无法定位本地工作区：{error}"))?;
    let mut cleaned = CLEANED_DIRS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    match fs::read(data_dir.join(JOURNAL)) {
        Ok(bytes) => {
            let journal: Journal = serde_json::from_slice(&bytes)
                .map_err(|_| "恢复日志无法读取，已停止打开数据，请联系维护者处理。".to_string())?;
            validate_journal(data_dir, &journal)?;
            if journal.state == JournalState::Swapping {
                roll_back(data_dir, &journal.id).map_err(|error| {
                    super::block_until_restart();
                    format!("无法回滚上次未完成的替换：{error}；请重启应用后再次尝试恢复")
                })?;
                ROLLED_BACK.store(true, Ordering::Relaxed);
            }
            finish(data_dir, &journal.id)?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("无法读取恢复日志：{error}")),
    }
    match fs::remove_file(data_dir.join(JOURNAL_TEMP)) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("无法清理恢复日志暂存文件：{error}")),
    }
    // Staging folders are only removed once per process, so they never vanish under a running load.
    if !cleaned.iter().any(|dir| dir == &identity) {
        let _ = fs::remove_dir_all(data_dir.join(RESTORE_STAGING));
        let _ = fs::remove_dir_all(data_dir.join(backup::BACKUP_STAGING));
        cleaned.push(identity);
    }
    Ok(())
}

/// Expose retained originals even when metadata cannot be read; cleanup errors remain visible.
pub(crate) fn has_restore_previous(data_dir: &Path) -> bool {
    !matches!(fs::symlink_metadata(data_dir.join(RESTORE_PREVIOUS)), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

/// Called only after the native UI confirms deletion. Never clean an active recovery journal.
pub(crate) fn cleanup_restore_previous(data_dir: &Path) -> Result<(), String> {
    let _exclusive = exclusive_access()?;
    match fs::symlink_metadata(data_dir.join(JOURNAL)) {
        Ok(_) => return Err("存在未处理的恢复日志，请重启应用后再清理。".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("无法检查恢复日志：{error}")),
    }
    let previous = data_dir.join(RESTORE_PREVIOUS);
    real_directory_or_missing(&previous)?;
    if !has_restore_previous(data_dir) {
        return Ok(());
    }
    // A damaged/foreign entry should be inspected rather than interpreted as an owned backup.
    for entry in fs::read_dir(&previous).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry.file_name().to_str().is_some_and(valid_id) {
            return Err("恢复前副本目录含有无法识别的条目，已停止清理。".into());
        }
        real_directory_or_missing(&entry.path())?;
    }
    fs::remove_dir_all(&previous).map_err(|error| format!("无法清理恢复前副本：{error}"))?;
    sync_directory(data_dir).map_err(|error| format!("无法同步清理结果：{error}"))
}

/// Recovery paths come only from generated identifiers, never from unchecked journal strings.
fn valid_id(id: &str) -> bool {
    id.split_once('-').is_some_and(|(timestamp, sequence)| {
        timestamp.len() == 17
            && timestamp.bytes().all(|byte| byte.is_ascii_digit())
            && !sequence.is_empty()
            && sequence.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn real_directory_or_missing(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => Err("恢复目录不是应用创建的普通目录，已停止处理。".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn validate_journal(data_dir: &Path, journal: &Journal) -> Result<(), String> {
    if !valid_id(&journal.id) || journal.previous != format!("{RESTORE_PREVIOUS}/{}", journal.id) {
        return Err("恢复日志路径无效，已停止打开数据，请联系维护者处理。".into());
    }
    for directory in [RESTORE_PREVIOUS, RESTORE_STAGING] {
        real_directory_or_missing(&data_dir.join(directory))?;
        real_directory_or_missing(&data_dir.join(directory).join(&journal.id))?;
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
    if fs::symlink_metadata(data_dir.join(JOURNAL)).is_ok() {
        return Err("本机有未处理的恢复日志，请重启应用后重试".into());
    }
    real_directory_or_missing(&data_dir.join(RESTORE_PREVIOUS))?;
    let previous = data_dir.join(RESTORE_PREVIOUS).join(id);
    if fs::symlink_metadata(&previous).is_ok() {
        return Err("恢复前数据目录已存在，已停止替换".into());
    }
    // New files and original files must reach disk before durable rename/commit records do.
    sync_tree(staged).map_err(|error| format!("无法同步恢复副本：{error}"))?;
    sync_file(&data_dir.join(DATABASE))
        .and_then(|()| sync_tree(&data_dir.join(ATTACHMENTS)))
        .map_err(|error| format!("无法同步恢复前数据：{error}"))?;

    let rollback = |error: String| -> Result<(), String> {
        roll_back(data_dir, id).map_err(|rollback| {
            // Keep the swapping journal and remaining originals for the next startup attempt.
            super::block_until_restart();
            format!("{error}；回滚未完成（{rollback}），请重启应用，启动时会再次尝试恢复原有数据")
        })?;
        finish(data_dir, id)
            .map_err(|cleanup| format!("{error}；原有数据已回到原位，但{cleanup}"))?;
        Err(format!("{error}。已保留原有数据"))
    };
    if let Err(error) = write_journal_with(data_dir, id, JournalState::Swapping, fault) {
        return if error.installed {
            rollback(format!("无法同步恢复日志：{}", error.error))
        } else {
            Err(format!("无法写入恢复日志：{}", error.error))
        };
    }
    let swap = || -> Result<(), String> {
        let io = |error: io::Error| error.to_string();
        fs::create_dir_all(&previous).map_err(io)?;
        sync_directory(&data_dir.join(RESTORE_PREVIOUS)).map_err(io)?;
        sync_directory(data_dir).map_err(io)?;
        for name in [DATABASE, ATTACHMENTS] {
            if data_dir.join(name).exists() {
                fs::rename(data_dir.join(name), previous.join(name)).map_err(io)?;
            }
            if name == DATABASE {
                fault(Step::DatabaseMovedAside)?;
            }
        }
        sync_directory(&previous)
            .and_then(|()| sync_directory(data_dir))
            .map_err(io)?;
        fault(Step::MovedAside)?;
        for name in [DATABASE, ATTACHMENTS] {
            fs::rename(staged.join(name), data_dir.join(name)).map_err(io)?;
            if name == DATABASE {
                fault(Step::DatabaseMovedIn)?;
            }
        }
        sync_directory(staged)
            .and_then(|()| sync_directory(data_dir))
            .map_err(io)?;
        fault(Step::MovedIn)?;
        initialize_database(data_dir)?;
        let opened = configured_connection(&data_dir.join(DATABASE)).map_err(|e| e.to_string())?;
        backup::check_clean(&opened).map_err(|error| error.to_string())?;
        drop(opened);
        fault(Step::Opened)?;
        sync_file(&data_dir.join(DATABASE)).map_err(io)?;
        sync_directory(data_dir).map_err(io)
    };
    if let Err(error) = swap() {
        return rollback(error);
    }
    match write_journal_with(data_dir, id, JournalState::Committed, fault) {
        Ok(()) => {
            finish(data_dir, id).map_err(|cleanup| format!("新数据已替换，但{cleanup}"))?;
            Ok(())
        }
        Err(error) if error.installed => {
            // The committed state is already visible. Rolling back here could leave a committed
            // log above partially restored originals, causing startup to delete the only copies.
            // Retain both sets and stop access; startup honors the installed committed journal.
            super::block_until_restart();
            Err(format!("新数据已替换，但无法确认提交日志已同步（{}）；已保留恢复前副本，请重启应用完成处理", error.error))
        }
        Err(error) => rollback(format!("无法写入提交日志：{}", error.error)),
    }
}

fn sync_tree(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_file() {
        return sync_file(path);
    }
    if !metadata.file_type().is_dir() {
        return Err(io::Error::other("恢复数据包含非普通文件"));
    }
    for entry in fs::read_dir(path)? {
        sync_tree(&entry?.path())?;
    }
    sync_directory(path)
}

fn sync_file(path: &Path) -> io::Result<()> {
    let mut options = File::options();
    options.read(true);
    // Windows FlushFileBuffers requires GENERIC_WRITE, even when no bytes are changed.
    #[cfg(windows)]
    options.write(true);
    options.open(path)?.sync_all()
}

fn sync_directory(path: &Path) -> io::Result<()> {
    // Rust's standard directory handle syncing is available on Unix; Windows files still use
    // sync_all, while real Windows rename/share-mode behavior is covered by platform acceptance.
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Moves everything saved under `.restore-previous/<id>/` back into place.
fn roll_back(data_dir: &Path, id: &str) -> io::Result<()> {
    let previous = data_dir.join(RESTORE_PREVIOUS).join(id);
    for name in [DATABASE, ATTACHMENTS] {
        let saved = previous.join(name);
        match fs::symlink_metadata(&saved) {
            Ok(_) => {
                remove_path(&data_dir.join(name))?;
                fs::rename(saved, data_dir.join(name))?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    // A journal left here belongs to the replacement database and must not touch the original.
    remove_path(&data_dir.join(format!("{DATABASE}-journal")))?;
    match fs::symlink_metadata(&previous) {
        Ok(metadata) if metadata.is_dir() => sync_directory(&previous)?,
        Ok(_) => return Err(io::Error::other("恢复前副本不是普通目录")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    sync_directory(data_dir)
}

/// Remove the authoritative log durably before best-effort orphan cleanup. A retained swapping
/// log must never be retried under new business connections, even after rollback already finished.
fn finish(data_dir: &Path, id: &str) -> Result<(), String> {
    let removed = match fs::remove_file(data_dir.join(JOURNAL)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    };
    removed
        .and_then(|()| sync_directory(data_dir))
        .map_err(|error| {
            super::block_until_restart();
            format!("恢复日志无法清理或同步（{error}），请重启应用后继续处理")
        })?;
    // Journal removal failure leaves all originals untouched. Once removal is durable, leftover
    // originals are harmless orphans exposed by has_restore_previous for explicit user cleanup.
    let _ = fs::remove_dir_all(data_dir.join(RESTORE_PREVIOUS).join(id));
    let _ = fs::remove_dir(data_dir.join(RESTORE_PREVIOUS));
    let _ = fs::remove_dir_all(data_dir.join(RESTORE_STAGING).join(id));
    let _ = fs::remove_dir(data_dir.join(RESTORE_STAGING));
    Ok(())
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

struct JournalWriteError {
    error: io::Error,
    installed: bool,
}

/// Distinguish a failed write from a failed sync after rename: installed state is authoritative
/// for process recovery even when its power-loss durability could not be confirmed.
fn write_journal_with(
    data_dir: &Path,
    id: &str,
    state: JournalState,
    fault: Fault<'_>,
) -> Result<(), JournalWriteError> {
    let journal = Journal {
        id: id.into(),
        state,
        previous: format!("{RESTORE_PREVIOUS}/{id}"),
    };
    let temporary = data_dir.join(JOURNAL_TEMP);
    let mut installed = false;
    let mut owned = false;
    let mut write = || -> io::Result<()> {
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        owned = true;
        file.write_all(&serde_json::to_vec(&journal)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, data_dir.join(JOURNAL))?;
        installed = true;
        fault(if state == JournalState::Committed {
            Step::CommittedJournalInstalled
        } else {
            Step::SwappingJournalInstalled
        })
        .map_err(io::Error::other)?;
        sync_directory(data_dir)
    };
    write().map_err(|error| {
        if owned && !installed {
            let _ = fs::remove_file(&temporary);
        }
        JournalWriteError { error, installed }
    })
}

#[cfg(test)]
fn write_journal(data_dir: &Path, id: &str, state: JournalState) -> io::Result<()> {
    write_journal_with(data_dir, id, state, &|_| Ok(())).map_err(|error| error.error)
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
        JOURNAL_TEMP,
        RESTORE_PREVIOUS,
        RESTORE_STAGING,
        backup::BACKUP_STAGING,
    ]
    .into_iter()
    .filter(|name| data_dir.join(name).exists())
    .collect()
}

#[cfg(test)]
mod tests;
