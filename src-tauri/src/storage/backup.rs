//! `.tqbackup` snapshots, portable archive validation and private restore staging.
//! Normal backups and pre-replacement safety backups share one format and writer.

use super::{configured_connection, unique_id, StagingDir, ATTACHMENTS, DATABASE, SCHEMA_VERSION};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

#[cfg(test)]
pub(super) mod tests;

pub(super) const BACKUP_STAGING: &str = ".backup-staging";
pub(super) const SAFETY_BACKUPS: &str = "safety-backups";
const SAFETY_PREFIX: &str = "恢复前-";
const SAFETY_KEEP: usize = 3;
const FORMAT: &str = "tradequill-backup";
const FORMAT_VERSION: u32 = 1;
const MANIFEST: &str = "manifest.json";
const MANIFEST_LIMIT: u64 = 16 * 1024 * 1024;

type AnyResult<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    format: String,
    format_version: u32,
    product: String,
    app_version: String,
    pub(crate) schema_version: i64,
    pub(crate) created_at: String,
    pub(crate) source_platform: String,
    pub(crate) counts: Counts,
    files: Vec<FileEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Counts {
    pub(crate) customers: i64,
    pub(crate) orders: i64,
    pub(crate) knowledge_documents: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FileEntry {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupResult {
    pub(crate) file_name: String,
    pub(crate) size: u64,
    pub(crate) schema_version: i64,
    pub(crate) created_at: String,
}

/// Creates a snapshot under the data gate, then packages only that private copy without the gate.
/// Paths are supplied by Rust dialogs, never accepted from the frontend.
pub(crate) fn create_backup(data_dir: &Path, target: &Path) -> Result<BackupResult, String> {
    let directory = data_dir.canonicalize().map_err(|error| error.to_string())?;
    let target_parent = target
        .parent()
        .ok_or("备份文件路径无效。")?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if target_parent.starts_with(&directory)
        || target
            .canonicalize()
            .is_ok_and(|path| path.starts_with(&directory))
    {
        return Err("请将备份保存在应用数据目录之外。".into());
    }
    let (staging, manifest) = {
        let _exclusive = super::exclusive_access()?;
        super::initialize(data_dir.to_path_buf())?;
        let staging = snapshot_directory(data_dir).map_err(|error| error.to_string())?;
        let manifest = snapshot(data_dir, &staging.0).map_err(|error| error.to_string())?;
        (staging, manifest)
    };
    write_archive(&staging.0, &manifest, target)?;
    Ok(BackupResult {
        file_name: target
            .file_name()
            .ok_or("备份文件路径无效。")?
            .to_string_lossy()
            .into_owned(),
        size: fs::metadata(target)
            .map_err(|error| error.to_string())?
            .len(),
        schema_version: manifest.schema_version,
        created_at: manifest.created_at,
    })
}

/// Performs all restore checks and migrations on an isolated temporary copy, then removes it.
pub(crate) fn verify_backup(data_dir: &Path, source: &Path) -> Result<Manifest, String> {
    let staging = data_dir.join(".restore-staging").join(unique_id());
    let manifest = verify_and_extract(data_dir, source, &staging)?;
    drop(StagingDir(staging));
    Ok(manifest)
}

/// Extracts and migrates into a fresh caller-owned directory. On success it contains the database
/// at its root and `attachments/`; the returned manifest retains the source schema and counts.
/// The caller owns successful staging cleanup. Errors remove only the directory created here.
pub(crate) fn verify_and_extract(
    data_dir: &Path,
    source: &Path,
    staging: &Path,
) -> Result<Manifest, String> {
    if staging.parent() != Some(data_dir.join(".restore-staging").as_path())
        || staging.file_name().is_none()
    {
        return Err("恢复暂存目录无效。".into());
    }
    let (mut archive, manifest) = inspect_archive(source).map_err(|error| error.to_string())?;
    require_space(
        data_dir,
        total_size(&manifest).map_err(|error| error.to_string())?,
        22,
    )
    .map_err(|error| error.to_string())?;
    owned_directory(&data_dir.join(".restore-staging")).map_err(|error| error.to_string())?;
    fs::create_dir(staging).map_err(|error| error.to_string())?;
    let mut extract = || -> AnyResult<()> {
        consume_archive(&mut archive, &manifest, Some(staging))?;
        fs::create_dir_all(staging.join(ATTACHMENTS))?;
        validate_database(staging, &manifest)
    };
    if let Err(error) = extract() {
        drop(StagingDir(staging.into()));
        return Err(error.to_string());
    }
    Ok(manifest)
}

/// Accept an existing real directory, never a symlink/reparse point masquerading as staging.
fn owned_directory(directory: &Path) -> AnyResult<()> {
    match fs::create_dir(directory) {
        Ok(()) => Ok(()),
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(directory)?.file_type().is_dir() =>
        {
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}

fn validate_database(staging: &Path, manifest: &Manifest) -> AnyResult<()> {
    let database =
        Connection::open_with_flags(staging.join(DATABASE), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    check_clean(&database)?;
    let version: i64 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err("备份由更新版本的 TradeQuill 创建，请升级应用后再恢复。".into());
    }
    if version <= 0 || version != manifest.schema_version {
        return Err("备份数据库版本与清单不一致或无效。".into());
    }
    let product: String = database.query_row(
        "SELECT value FROM app_metadata WHERE key='product'",
        [],
        |row| row.get(0),
    )?;
    if product != "TradeQuill" {
        return Err("不是 TradeQuill 备份数据库。".into());
    }
    let count = |table: &str, introduced: i64| -> rusqlite::Result<i64> {
        if version < introduced {
            return Ok(0);
        }
        database.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
    };
    let actual = Counts {
        customers: count("customers", 2)?,
        orders: count("orders", 4)?,
        knowledge_documents: count("knowledge_documents", 3)?,
    };
    if actual != manifest.counts {
        return Err("备份记录数量与清单不一致。".into());
    }
    drop(database);
    super::initialize_database(staging)?;
    check_clean(&configured_connection(&staging.join(DATABASE))?)?;
    Ok(())
}

/// Writes and verifies `safety-backups/恢复前-<time>.tqbackup` for the current data, then keeps
/// only the newest three. The caller must hold the exclusive data gate.
pub(super) fn write_safety_backup(data_dir: &Path) -> Result<PathBuf, String> {
    let staging = snapshot_directory(data_dir).map_err(|error| error.to_string())?;
    let manifest = snapshot(data_dir, &staging.0).map_err(|error| error.to_string())?;
    let directory = data_dir.join(SAFETY_BACKUPS);
    owned_directory(&directory).map_err(|error| error.to_string())?;
    let stem = format!(
        "{SAFETY_PREFIX}{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let mut target = directory.join(format!("{stem}.tqbackup"));
    let mut suffix = 2;
    while target.exists() {
        target = directory.join(format!("{stem}-{suffix}.tqbackup"));
        suffix += 1;
    }
    write_archive(&staging.0, &manifest, &target)?;
    prune_safety_backups(&directory);
    Ok(target)
}

fn snapshot_directory(data_dir: &Path) -> AnyResult<StagingDir> {
    owned_directory(&data_dir.join(BACKUP_STAGING))?;
    let path = data_dir.join(BACKUP_STAGING).join(unique_id());
    fs::create_dir(&path)?;
    Ok(StagingDir(path))
}

/// Consistent copy of the database and attachments into `staging` (section 3.1).
fn snapshot(data_dir: &Path, staging: &Path) -> AnyResult<Manifest> {
    fs::create_dir_all(staging.join("data"))?;
    let copy = staging.join("data").join(DATABASE);
    let live = configured_connection(&data_dir.join(DATABASE))?;
    // The first read lets SQLite roll back any hot journal before the copy is taken.
    live.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
    if data_dir.join(format!("{DATABASE}-journal")).exists() {
        return Err("数据库有未完成的写入记录，请重启应用后重试。".into());
    }
    live.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
    drop(live);

    let database = configured_connection(&copy)?;
    database.execute_batch("DELETE FROM knowledge_import_previews; VACUUM;")?;
    check_clean(&database)?;
    let schema_version: i64 =
        database.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let product: String = database.query_row(
        "SELECT value FROM app_metadata WHERE key = 'product'",
        [],
        |row| row.get(0),
    )?;
    let count = |table: &str| -> rusqlite::Result<i64> {
        database.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
    };
    let counts = Counts {
        customers: count("customers")?,
        orders: count("orders")?,
        knowledge_documents: count("knowledge_documents")?,
    };
    drop(database);

    let mut paths = vec![format!("data/{DATABASE}")];
    copy_attachments(
        &data_dir.join(ATTACHMENTS),
        &staging.join(ATTACHMENTS),
        ATTACHMENTS,
        &mut paths,
    )?;
    let files = paths
        .into_iter()
        .map(|path| {
            let (size, sha256) = hash(File::open(staging.join(&path))?)?;
            Ok(FileEntry { path, size, sha256 })
        })
        .collect::<AnyResult<_>>()?;
    Ok(Manifest {
        format: FORMAT.into(),
        format_version: FORMAT_VERSION,
        product,
        app_version: env!("CARGO_PKG_VERSION").into(),
        schema_version,
        created_at: chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string(),
        source_platform: if cfg!(target_os = "windows") {
            "windows"
        } else {
            "macos"
        }
        .into(),
        counts,
        files,
    })
}

pub(super) fn check_clean(database: &Connection) -> AnyResult<()> {
    let integrity: String = database.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err("数据库完整性检查未通过。".into());
    }
    let violations = database
        .prepare("PRAGMA foreign_key_check")?
        .query([])?
        .next()?
        .is_some();
    if violations {
        return Err("数据库存在无效的关联记录。".into());
    }
    Ok(())
}

/// Copies regular files only; links and special files abort instead of being followed.
fn copy_attachments(
    source: &Path,
    target: &Path,
    prefix: &str,
    paths: &mut Vec<String>,
) -> AnyResult<()> {
    match fs::symlink_metadata(source) {
        Ok(metadata) if !metadata.file_type().is_dir() => {
            return Err(format!("附件目录中有链接或特殊文件：{prefix}，已中止备份。").into())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
        _ => {}
    }
    fs::create_dir_all(target)?;
    let entries = match fs::read_dir(source) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let mut names = HashSet::new();
    for entry in entries {
        let entry = entry?;
        let name: String = entry
            .file_name()
            .into_string()
            .map_err(|_| "附件文件名不是有效 Unicode。")?
            .nfc()
            .collect();
        let relative = format!("{prefix}/{name}");
        valid_file_path(&relative)?;
        if !names.insert(name.to_lowercase()) {
            return Err(format!("附件存在跨平台重名：{relative}").into());
        }
        let kind = fs::symlink_metadata(entry.path())?.file_type();
        if kind.is_dir() {
            copy_attachments(&entry.path(), &target.join(&name), &relative, paths)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target.join(&name))?;
            paths.push(relative);
        } else {
            return Err(format!("附件目录中有链接或特殊文件：{relative}，已中止备份。").into());
        }
    }
    Ok(())
}

fn hash(mut reader: impl Read) -> io::Result<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((size, format!("{:x}", hasher.finalize())))
}

/// Writes `<target>.partial`, syncs and verifies it, then renames it into place (section 3.3).
fn write_archive(staging: &Path, manifest: &Manifest, target: &Path) -> Result<(), String> {
    let mut partial_name = target.file_name().unwrap_or_default().to_os_string();
    partial_name.push(".partial");
    let partial = target.with_file_name(partial_name);
    require_space(
        target.parent().ok_or("备份文件路径无效。")?,
        total_size(manifest).map_err(|e| e.to_string())?,
        11,
    )
    .map_err(|error| error.to_string())?;
    // The partial belongs to us only after create_new succeeds. Never truncate or remove a file
    // left by a previous operation or another process.
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(&partial)
        .map_err(|error| format!("无法创建备份临时文件：{error}"))?;
    let write = || -> AnyResult<()> {
        let options = |size: u64| {
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                // Margin for deflate output that grows past the 4 GiB ZIP64 threshold.
                .large_file(size >= 1 << 31)
        };
        let mut zip = ZipWriter::new(file);
        zip.start_file(MANIFEST, options(0))?;
        zip.write_all(&serde_json::to_vec_pretty(manifest)?)?;
        for entry in &manifest.files {
            zip.start_file(entry.path.as_str(), options(entry.size))?;
            io::copy(&mut File::open(staging.join(&entry.path))?, &mut zip)?;
        }
        zip.finish()?.sync_all()?;
        verify_archive(&partial)?;
        fs::rename(&partial, target)?;
        Ok(())
    };
    write().map_err(|error| {
        let _ = fs::remove_file(&partial);
        format!("无法写出备份文件：{error}")
    })
}

fn total_size(manifest: &Manifest) -> AnyResult<u64> {
    manifest.files.iter().try_fold(0u64, |total, entry| {
        total
            .checked_add(entry.size)
            .ok_or_else(|| "备份大小溢出。".into())
    })
}

/// `tenths` is 11 for output, 22 for restore staging plus its safety backup. Use integer
/// arithmetic so the threshold is rounded up, including very large ZIP64 entries.
fn require_space(directory: &Path, size: u64, tenths: u64) -> AnyResult<()> {
    let needed = (u128::from(size) * u128::from(tenths)).div_ceil(10);
    if u128::from(fs2::available_space(directory)?) < needed {
        return Err("磁盘剩余空间不足，无法完成备份或恢复。".into());
    }
    Ok(())
}

/// Checks that every entry matches the manifest by path, size and SHA-256 (section 4.2, items 1–4).
pub(crate) fn verify_archive(path: &Path) -> AnyResult<Manifest> {
    let (mut archive, manifest) = inspect_archive(path)?;
    consume_archive(&mut archive, &manifest, None)?;
    Ok(manifest)
}

fn inspect_archive(path: &Path) -> AnyResult<(ZipArchive<File>, Manifest)> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    if archive.has_duplicate_names() {
        return Err("备份含有重复条目。".into());
    }
    archive.validate_header_consistency()?;
    let manifest: Manifest = {
        let mut bytes = Vec::new();
        let entry = archive.by_name(MANIFEST)?;
        if !entry.is_file()
            || entry.is_symlink()
            || entry.size() > MANIFEST_LIMIT
            || entry
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        {
            return Err("备份清单无效或超过大小限制。".into());
        }
        entry.take(MANIFEST_LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MANIFEST_LIMIT {
            return Err("备份清单超过大小限制。".into());
        }
        serde_json::from_slice(&bytes)?
    };
    if manifest.format != FORMAT || manifest.product != "TradeQuill" {
        return Err("不是 TradeQuill 备份文件。".into());
    }
    if manifest.format_version > FORMAT_VERSION {
        return Err("备份由更新版本的 TradeQuill 创建，请升级应用后再恢复。".into());
    }
    if manifest.format_version != FORMAT_VERSION
        || !matches!(manifest.source_platform.as_str(), "macos" | "windows")
    {
        return Err("备份格式或来源平台无效。".into());
    }
    let mut names = HashSet::new();
    let mut directories = HashSet::new();
    for listed in &manifest.files {
        valid_file_path(&listed.path)?;
        let normalized = listed.path.to_lowercase();
        if !names.insert(normalized.clone()) {
            return Err("备份含有跨平台重名的条目。".into());
        }
        let mut parent = normalized.as_str();
        while let Some((head, _)) = parent.rsplit_once('/') {
            directories.insert(head.to_owned());
            parent = head;
        }
        if listed.sha256.len() != 64 || !listed.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("备份清单中的 SHA-256 无效。".into());
        }
    }
    if names.iter().any(|name| directories.contains(name)) {
        return Err("备份文件与目录路径冲突。".into());
    }
    let mut expected: HashMap<&str, &FileEntry> = manifest
        .files
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    if !expected.contains_key(format!("data/{DATABASE}").as_str()) {
        return Err("备份缺少数据库条目。".into());
    }
    if expected.len() != manifest.files.len() || archive.len() != expected.len() + 1 {
        return Err("备份条目与清单不一致。".into());
    }
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let name = entry.name()?.into_owned();
        if name == MANIFEST {
            continue;
        }
        let Some(listed) = expected.remove(name.as_str()) else {
            return Err(format!("备份中有清单外的条目：{name}").into());
        };
        if !entry.is_file()
            || entry.is_symlink()
            || entry.enclosed_name().is_none()
            || name.contains('\\')
            || entry
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        {
            return Err(format!("备份条目路径无效：{name}").into());
        }
        if entry.size() != listed.size {
            return Err(format!("备份条目大小不符：{name}").into());
        }
    }
    if !expected.is_empty() {
        return Err("备份缺少清单列出的条目。".into());
    }
    total_size(&manifest)?;
    Ok((archive, manifest))
}

/// Use the same open ZIP handle for validation and extraction. Decompression writes no more
/// than each declared size, and the extra read also forces ZIP CRC verification at EOF.
fn consume_archive(
    archive: &mut ZipArchive<File>,
    manifest: &Manifest,
    staging: Option<&Path>,
) -> AnyResult<()> {
    for listed in &manifest.files {
        let mut entry = archive.by_name(&listed.path)?;
        let mut output: Box<dyn Write> = if let Some(staging) = staging {
            let relative = if listed.path == format!("data/{DATABASE}") {
                DATABASE
            } else {
                &listed.path
            };
            let target = staging.join(relative);
            fs::create_dir_all(target.parent().ok_or("备份条目路径无效。")?)?;
            Box::new(File::options().write(true).create_new(true).open(target)?)
        } else {
            Box::new(io::sink())
        };
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let remaining = listed.size - size;
            let limit = buffer
                .len()
                .min(remaining.saturating_add(1).try_into().unwrap_or(usize::MAX));
            let read = entry.read(&mut buffer[..limit])?;
            if read == 0 {
                break;
            }
            if read as u64 > remaining {
                return Err(format!("备份条目超过清单大小：{}", listed.path).into());
            }
            output.write_all(&buffer[..read])?;
            hasher.update(&buffer[..read]);
            size += read as u64;
        }
        if size != listed.size || format!("{:x}", hasher.finalize()) != listed.sha256 {
            return Err(format!("备份条目校验失败：{}", listed.path).into());
        }
    }
    Ok(())
}

/// Archive names use one portable interpretation on both macOS and Windows. Never sanitize an
/// untrusted path into a different path: refuse it before any extraction happens.
fn valid_file_path(path: &str) -> AnyResult<()> {
    if !path.nfc().eq(path.chars())
        || !(path == format!("data/{DATABASE}") || path.starts_with("attachments/"))
    {
        return Err(format!("备份条目路径无效：{path}").into());
    }
    for component in path.split('/') {
        let stem = component
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_uppercase();
        let device = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|number| {
                matches!(
                    number,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
        if component.is_empty()
            || matches!(component, "." | "..")
            || component.ends_with(['.', ' '])
            || component
                .chars()
                .any(|c| c.is_control() || "<>:\\\"|?*".contains(c))
            || device
        {
            return Err(format!("备份条目路径不能跨平台安全使用：{path}").into());
        }
    }
    Ok(())
}

/// Keeps the newest safety backups; failures here never undo the backup that was just written.
fn prune_safety_backups(directory: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut backups: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(SAFETY_PREFIX) && name.ends_with(".tqbackup")
        })
        .map(|entry| {
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok();
            // Same-second names get a "-2" suffix, so longer names are newer on a timestamp tie.
            let name = entry.file_name();
            (modified, name.len(), name, entry.path())
        })
        .collect();
    backups.sort_by(|left, right| right.cmp(left));
    for (_, _, _, path) in backups.into_iter().skip(SAFETY_KEEP) {
        let _ = fs::remove_file(path);
    }
}
