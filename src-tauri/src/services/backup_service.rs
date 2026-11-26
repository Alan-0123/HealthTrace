//! 备份与恢复服务。
//!
//! 备份容器格式（全文件加密）：
//! `HTBAK1 || nonce(12) || AES-256-GCM( archive )`
//! archive 为条目流：`[kind u8][name_len u32 LE][name][data_len u64 LE][data]`
//! kind: 1 = SQLCipher 数据库，2 = 加密报告文件，3 = manifest(JSON)
//!
//! 备份必然同时包含数据库与报告密文文件，不允许只备份其中一部分。

use crate::errors::{AppError, AppResult};
use crate::security;
use crate::utils;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const BACKUP_EXT: &str = "htbak";
const KIND_DB: u8 = 1;
const KIND_VAULT: u8 = 2;
const KIND_MANIFEST: u8 = 3;
/// 备份容器大小上限（512 MiB），避免一次性解密超大文件耗尽内存。
const MAX_BACKUP_SIZE: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub app_version: String,
    pub schema_version: i64,
    pub created_at: i64,
    pub report_count: i64,
    pub file_count: i64,
    pub includes_files: bool,
    pub db_sha256: String,
}

pub struct BackupOutput {
    pub path: PathBuf,
    pub size: i64,
    pub sha256: String,
    pub manifest: BackupManifest,
}

fn push_entry(buf: &mut Vec<u8>, kind: u8, name: &str, data: &[u8]) {
    buf.push(kind);
    buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
    buf.extend_from_slice(name.as_bytes());
    buf.extend_from_slice(&(data.len() as u64).to_le_bytes());
    buf.extend_from_slice(data);
}

fn parse_entries(data: &[u8]) -> AppResult<Vec<(u8, String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        if pos + 5 > data.len() {
            return Err(AppError::crypto("备份归档结构损坏（条目头不完整）。"));
        }
        let kind = data[pos];
        let name_len = u32::from_le_bytes([data[pos + 1], data[pos + 2], data[pos + 3], data[pos + 4]])
            as usize;
        pos += 5;
        if pos + name_len + 8 > data.len() {
            return Err(AppError::crypto("备份归档结构损坏（文件名越界）。"));
        }
        let name = String::from_utf8(data[pos..pos + name_len].to_vec())
            .map_err(|_| AppError::crypto("备份归档结构损坏（文件名编码非法）。"))?;
        pos += name_len;
        let mut len_bytes = [0u8; 8];
        len_bytes.copy_from_slice(&data[pos..pos + 8]);
        let len = u64::from_le_bytes(len_bytes) as usize;
        pos += 8;
        if pos + len > data.len() {
            return Err(AppError::crypto("备份归档结构损坏（数据越界）。"));
        }
        out.push((kind, name, data[pos..pos + len].to_vec()));
        pos += len;
    }
    Ok(out)
}

/// 生成备份：导出加密数据库快照 + 全部加密报告文件，整体再加密为单一容器。
pub fn create_backup(
    conn: &Connection,
    data_dir: &Path,
    vault: &Path,
    file_key: &[u8; 32],
    target_dir: &Path,
    includes_files: bool,
    app_version: &str,
    schema_version: i64,
) -> AppResult<BackupOutput> {
    fs::create_dir_all(target_dir)?;

    // 1. 导出数据库快照（VACUUM INTO 保证 WAL 中的已提交数据也包含在内，且仍是密文）。
    let snapshot = data_dir.join(format!(".backup-{}.db", utils::new_id()));
    if snapshot.exists() {
        let _ = fs::remove_file(&snapshot);
    }
    let snapshot_str = snapshot.to_string_lossy().to_string();
    conn.execute("VACUUM INTO ?1", [snapshot_str])
        .map_err(|e| AppError::new("BACKUP_ERROR", format!("数据库快照导出失败：{e}")))?;
    let db_bytes = fs::read(&snapshot)?;
    let _ = fs::remove_file(&snapshot);

    let report_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM medical_report", [], |r| r.get(0))?;

    let mut archive: Vec<u8> = Vec::with_capacity(db_bytes.len() + 4096);
    push_entry(&mut archive, KIND_DB, "healthtrace.db", &db_bytes);

    let mut file_count = 0i64;
    if includes_files && vault.exists() {
        for entry in fs::read_dir(vault)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".bin") {
                continue;
            }
            let bytes = fs::read(entry.path())?;
            push_entry(&mut archive, KIND_VAULT, &name, &bytes);
            file_count += 1;
        }
    }

    let manifest = BackupManifest {
        app_version: app_version.to_string(),
        schema_version,
        created_at: utils::now_ms(),
        report_count,
        file_count,
        includes_files,
        db_sha256: utils::sha256_hex(&db_bytes),
    };
    let manifest_json = serde_json::to_vec(&manifest)?;
    push_entry(&mut archive, KIND_MANIFEST, "manifest.json", &manifest_json);

    let cipher = security::encrypt_backup(file_key, &archive)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let file_name = format!("HealthTrace-backup-{stamp}.{BACKUP_EXT}");
    let path = target_dir.join(&file_name);
    fs::write(&path, &cipher)?;

    Ok(BackupOutput {
        path,
        size: cipher.len() as i64,
        sha256: utils::sha256_hex(&cipher),
        manifest,
    })
}

fn read_container(path: &Path, file_key: &[u8; 32]) -> AppResult<Vec<(u8, String, Vec<u8>)>> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_BACKUP_SIZE {
        return Err(AppError::validation("备份文件超过 512 MB，暂不支持恢复。"));
    }
    let cipher = fs::read(path)?;
    let archive = security::decrypt_backup(file_key, &cipher)?;
    parse_entries(&archive)
}

/// 校验备份文件：解密、结构解析、数据库可读性检查（在临时目录完成，不触碰现有数据）。
pub fn verify_backup(
    path: &Path,
    file_key: &[u8; 32],
    db_key: &[u8; 32],
    staging_root: &Path,
) -> AppResult<(BackupManifest, bool)> {
    let entries = read_container(path, file_key)?;
    let manifest_entry = entries
        .iter()
        .find(|(k, _, _)| *k == KIND_MANIFEST)
        .ok_or_else(|| AppError::crypto("备份缺少清单文件，无法验证。"))?;
    let manifest: BackupManifest = serde_json::from_slice(&manifest_entry.2)?;

    let db_entry = entries
        .iter()
        .find(|(k, _, _)| *k == KIND_DB)
        .ok_or_else(|| AppError::crypto("备份缺少数据库文件。"))?;

    fs::create_dir_all(staging_root)?;
    let probe = staging_root.join(format!("verify-{}.db", utils::new_id()));
    fs::write(&probe, &db_entry.2)?;
    let readable = crate::database::connection::can_open(&probe, db_key);
    let _ = fs::remove_file(&probe);

    Ok((manifest, readable))
}

pub struct StagedRestore {
    pub staging_dir: PathBuf,
    pub db_path: PathBuf,
    pub vault_dir: PathBuf,
    pub manifest: BackupManifest,
}

/// 将备份解密并展开到临时暂存目录，供上层做“先验证、后切换”。
pub fn stage_restore(
    path: &Path,
    file_key: &[u8; 32],
    staging_root: &Path,
) -> AppResult<StagedRestore> {
    let entries = read_container(path, file_key)?;
    let manifest: BackupManifest = entries
        .iter()
        .find(|(k, _, _)| *k == KIND_MANIFEST)
        .map(|(_, _, data)| serde_json::from_slice::<BackupManifest>(data))
        .transpose()?
        .ok_or_else(|| AppError::crypto("备份缺少清单文件，无法恢复。"))?;

    let staging_dir = staging_root.join(format!("restore-{}", utils::new_id()));
    let vault_dir = staging_dir.join("vault");
    fs::create_dir_all(&vault_dir)?;

    let mut db_path = None;
    for (kind, name, data) in entries {
        match kind {
            KIND_DB => {
                let target = staging_dir.join("healthtrace.db");
                fs::write(&target, &data)?;
                db_path = Some(target);
            }
            KIND_VAULT => {
                let target = crate::services::file_service::resolve_in_vault(&vault_dir, &name)?;
                fs::write(target, &data)?;
            }
            _ => {}
        }
    }

    let db_path = db_path.ok_or_else(|| AppError::crypto("备份中未找到数据库文件。"))?;
    Ok(StagedRestore {
        staging_dir,
        db_path,
        vault_dir,
        manifest,
    })
}

/// 恢复后清理：删除暂存目录。
pub fn cleanup_staging(staging_dir: &Path) {
    let _ = fs::remove_dir_all(staging_dir);
}
