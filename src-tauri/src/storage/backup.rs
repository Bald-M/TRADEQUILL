//! `.tqbackup` snapshots (docs/backup-restore.md section 3). Currently used for the
//! pre-replacement safety backup; the create/verify commands of #81 reuse these pieces.

use super::{configured_connection, unique_id, StagingDir, ATTACHMENTS, DATABASE};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    error::Error,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub(super) const BACKUP_STAGING: &str = ".backup-staging";
pub(super) const SAFETY_BACKUPS: &str = "safety-backups";
const SAFETY_PREFIX: &str = "恢复前-";
const SAFETY_KEEP: usize = 3;
const FORMAT: &str = "tradequill-backup";
const FORMAT_VERSION: u32 = 1;
const MANIFEST: &str = "manifest.json";
const MANIFEST_LIMIT: u64 = 16 * 1024 * 1024;

type AnyResult<T> = Result<T, Box<dyn Error>>;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    format: String,
    format_version: u32,
    product: String,
    app_version: String,
    pub(crate) schema_version: i64,
    created_at: String,
    source_platform: String,
    pub(crate) counts: Counts,
    files: Vec<FileEntry>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Counts {
    pub(crate) customers: i64,
    pub(crate) orders: i64,
    pub(crate) knowledge_documents: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileEntry {
    path: String,
    size: u64,
    sha256: String,
}

/// Writes and verifies `safety-backups/恢复前-<time>.tqbackup` for the current data, then keeps
/// only the newest three. The caller must hold the exclusive data gate.
pub(super) fn write_safety_backup(data_dir: &Path) -> Result<PathBuf, String> {
    let staging = StagingDir(data_dir.join(BACKUP_STAGING).join(unique_id()));
    let manifest = snapshot(data_dir, &staging.0).map_err(|error| error.to_string())?;
    let directory = data_dir.join(SAFETY_BACKUPS);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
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

/// Consistent copy of the database and attachments into `staging` (section 3.1).
fn snapshot(data_dir: &Path, staging: &Path) -> AnyResult<Manifest> {
    fs::create_dir_all(staging.join("data"))?;
    let copy = staging.join("data").join(DATABASE);
    let live = configured_connection(&data_dir.join(DATABASE))?;
    // The first read lets SQLite roll back any hot journal before the copy is taken.
    live.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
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
    fs::create_dir_all(target)?;
    let entries = match fs::read_dir(source) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}/{name}");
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
    let write = || -> AnyResult<()> {
        let options = |size: u64| {
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                // Margin for deflate output that grows past the 4 GiB ZIP64 threshold.
                .large_file(size >= 1 << 31)
        };
        let mut zip = ZipWriter::new(File::create(&partial)?);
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

/// Checks that every entry matches the manifest by path, size and SHA-256 (section 4.2, items 1–4).
pub(crate) fn verify_archive(path: &Path) -> AnyResult<Manifest> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    let manifest: Manifest = {
        let mut bytes = Vec::new();
        archive
            .by_name(MANIFEST)?
            .take(MANIFEST_LIMIT)
            .read_to_end(&mut bytes)?;
        serde_json::from_slice(&bytes)?
    };
    if manifest.format != FORMAT || manifest.product != "TradeQuill" {
        return Err("不是 TradeQuill 备份文件。".into());
    }
    if manifest.format_version > FORMAT_VERSION {
        return Err("备份由更新版本的 TradeQuill 创建，请升级应用后再恢复。".into());
    }
    let mut expected: HashMap<&str, &FileEntry> = manifest
        .files
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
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
        {
            return Err(format!("备份条目路径无效：{name}").into());
        }
        if entry.size() != listed.size {
            return Err(format!("备份条目大小不符：{name}").into());
        }
        let (size, sha256) = hash(entry.take(listed.size + 1))?;
        if size != listed.size || sha256 != listed.sha256 {
            return Err(format!("备份条目校验失败：{name}").into());
        }
    }
    if !expected.is_empty() {
        return Err("备份缺少清单列出的条目。".into());
    }
    Ok(manifest)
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
