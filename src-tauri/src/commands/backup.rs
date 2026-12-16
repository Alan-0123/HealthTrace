//! 备份与恢复命令。
//!
//! 恢复流程遵循“先校验、再落地、可回退”：暂存解密 → 验证数据库可读 → 关闭当前库
//! → 旧数据重命名为 .bak-时间戳 → 写入新数据 → 重新解锁；任一步失败即回滚。

use crate::database::repository::{backup as backup_repo, config};
use crate::database::{migrations, connection};
use crate::errors::{AppError, AppResult};
use crate::models::{BackupRecord, BackupStatus, BackupVerifyResult, DeleteBackupOutcome};
use crate::security::DerivedKeys;
use crate::services::backup_service;
use crate::state::AppState;
use crate::utils;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

pub fn backup_status(state: &AppState, conn: &rusqlite::Connection) -> AppResult<BackupStatus> {
    let (count, total_size) = backup_repo::summary(conn)?;
    let latest = backup_repo::latest(conn)?;
    let dir = config::get(conn, "backup_dir")?
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| state.default_backup_dir().to_string_lossy().to_string());
    Ok(BackupStatus {
        backup_dir: dir,
        count,
        total_size,
        last_backup_at: latest.as_ref().map(|b| {
            chrono::DateTime::from_timestamp_millis(b.created_at)
                .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_default()
        }),
        last_backup_path: latest.map(|b| b.file_path),
    })
}

#[tauri::command]
pub fn get_backup_status(state: State<'_, Arc<AppState>>) -> AppResult<BackupStatus> {
    let st = state.inner().clone();
    state.with_db(move |conn| backup_status(&st, conn))
}

#[tauri::command]
pub fn get_backup_records(state: State<'_, Arc<AppState>>) -> AppResult<Vec<BackupRecord>> {
    state.with_db(|conn| backup_repo::list(conn, 50))
}

/// 删除一条备份：按记录中的路径物理删除本地文件，再移除数据库记录。
///
/// - 文件存在但删除失败：返回错误，保留记录，用户可重试。
/// - 文件不存在（可能已被手动删除）：提示并仍删除记录，清理孤儿数据。
/// - 仅允许删除 .htbak 文件，避免被篡改的记录删掉无关文件。
#[tauri::command]
pub fn delete_backup(
    state: State<'_, Arc<AppState>>,
    record_id: String,
) -> AppResult<DeleteBackupOutcome> {
    let id = record_id.trim();
    if id.is_empty() {
        return Err(AppError::validation("备份记录 ID 不能为空。"));
    }

    let record = state.with_db(|conn| backup_repo::find_by_id(conn, id))?
        .ok_or_else(|| AppError::not_found("备份记录不存在，可能已被删除。"))?;

    let path = PathBuf::from(&record.file_path);
    if path.extension().and_then(|e| e.to_str()) != Some("htbak") {
        return Err(AppError::validation("备份文件路径无效，已拒绝删除。"));
    }

    let file_missing = !path.is_file();
    if !file_missing {
        fs::remove_file(&path)
            .map_err(|e| AppError::io_err(format!("删除备份文件失败：{e}。请检查文件是否被其它程序占用。")))?;
    }

    // 文件已处理（或本就不存在），此时才移除记录；若失败则文件已删但记录残留，
    // 下次列表刷新可通过路径校验识别为孤儿记录，不会静默累积错误。
    state.with_db(|conn| backup_repo::delete(conn, id))?;

    Ok(DeleteBackupOutcome {
        file_missing,
        file_name: record.file_name,
    })
}

/// 备份核心逻辑，供手动备份命令与自动备份共用。
/// source: "manual" 或 "auto"，用于区分来源、限制清理范围。
pub(crate) fn create_backup_inner(
    state: &Arc<AppState>,
    target_dir: Option<String>,
    include_files: Option<bool>,
    source: &str,
) -> AppResult<BackupRecord> {
    let file_key = state.file_key()?;
    let vault = state.vault_dir();
    let data_dir = state.data_dir().to_path_buf();
    let default_dir = state.default_backup_dir();
    let include_files = include_files.unwrap_or(true);

    state.with_db(|conn| {
        let dir = target_dir
            .as_ref()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                config::get(conn, "backup_dir")
                    .ok()
                    .flatten()
                    .filter(|v| !v.trim().is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or(default_dir);

        let schema_version: i64 = conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?;

        let output = backup_service::create_backup(
            conn,
            &data_dir,
            &vault,
            &file_key,
            &dir,
            include_files,
            env!("CARGO_PKG_VERSION"),
            schema_version,
        )?;

        let file_name = output
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "backup.htbak".to_string());
        let path_text = output.path.to_string_lossy().to_string();
        let id = backup_repo::insert(
            conn,
            &file_name,
            &path_text,
            output.size,
            &output.sha256,
            include_files,
            output.manifest.report_count,
            output.manifest.file_count,
            "success",
            source,
        )?;
        let _ = config::set(conn, "backup_dir", &dir.to_string_lossy());
        if source == "auto" {
            let _ = config::set(conn, "last_auto_backup_at", &utils::now_ms().to_string());
        }

        Ok(BackupRecord {
            id,
            file_name,
            file_path: path_text,
            size: output.size,
            sha256: output.sha256,
            includes_files: include_files,
            report_count: output.manifest.report_count,
            file_count: output.manifest.file_count,
            status: "success".to_string(),
            created_at: output.manifest.created_at,
        })
    })
}

#[tauri::command]
pub fn create_backup(
    state: State<'_, Arc<AppState>>,
    target_dir: Option<String>,
    include_files: Option<bool>,
) -> AppResult<BackupRecord> {
    create_backup_inner(state.inner(), target_dir, include_files, "manual")
}

/// 判断定时备份是否到期（weekly/monthly）；off 与 on_exit 恒为 false。
/// last_auto_backup_at 缺失时视为到期，便于首次启用后立即备份一次。
pub(crate) fn scheduled_backup_due(state: &Arc<AppState>) -> bool {
    let due = state.with_db(|conn| {
        let mode = config::get(conn, "auto_backup_mode")?.unwrap_or_else(|| "off".to_string());
        if mode != "weekly" && mode != "monthly" {
            return Ok(false);
        }
        let last = config::get_int(conn, "last_auto_backup_at", 0)?;
        if last <= 0 {
            return Ok(true);
        }
        let interval_ms: i64 = if mode == "weekly" { 7 } else { 30 } * 24 * 60 * 60 * 1000;
        Ok(utils::now_ms() - last >= interval_ms)
    });
    due.unwrap_or(false)
}

/// 自动备份执行入口（由退出事件与定时守护调用）。
/// 返回是否真正生成了备份；锁定状态下静默跳过，不产生错误。
pub(crate) fn run_auto_backup(state: &Arc<AppState>) -> bool {
    // 锁定时 file_key() 会失败，直接跳过。
    if !state.is_unlocked() {
        return false;
    }
    let include_files = state
        .with_db(|conn| Ok(config::get_int(conn, "auto_backup_include_files", 1)? != 0))
        .unwrap_or(true);

    match create_backup_inner(state, None, Some(include_files), "auto") {
        Ok(_) => {
            prune_auto_backups(state);
            true
        }
        Err(_) => false,
    }
}

/// 按保留份数清理自动备份；只处理 source='auto' 的记录与文件，绝不触碰手动备份。
fn prune_auto_backups(state: &Arc<AppState>) {
    let (keep, doomed) = match state.with_db(|conn| {
        let keep = config::get_int(conn, "auto_backup_keep", 5)?.clamp(1, 20);
        let mut list = backup_repo::list_by_source(conn, "auto")?;
        // list 已按时间倒序，保留前 keep 条，其余待删。
        let doomed: Vec<(String, String)> = list
            .drain(keep as usize..)
            .map(|r| (r.id, r.file_path))
            .collect();
        Ok((keep, doomed))
    }) {
        Ok(v) => v,
        Err(_) => return,
    };

    if keep >= 1 {
        for (id, path) in doomed {
            // 仅删除 .htbak 备份文件，避免误删任意路径。
            if path.ends_with(".htbak") {
                let _ = fs::remove_file(&path);
            }
            let _ = state.with_db(|conn| backup_repo::delete(conn, &id));
        }
    }
}

#[tauri::command]
pub fn verify_backup(
    state: State<'_, Arc<AppState>>,
    backup_path: String,
) -> AppResult<BackupVerifyResult> {
    let path = PathBuf::from(backup_path.trim());
    if !path.is_file() {
        return Err(AppError::validation("备份文件不存在，请重新选择。"));
    }
    let file_key = state.file_key()?;
    let db_key = state.db_key()?;
    let staging = state.staging_root();
    fs::create_dir_all(&staging)?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let size = fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(0);

    match backup_service::verify_backup(&path, &file_key, &db_key, &staging) {
        Ok((manifest, db_readable)) => Ok(BackupVerifyResult {
            valid: db_readable,
            file_name,
            size,
            created_at: chrono::DateTime::from_timestamp_millis(manifest.created_at)
                .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()),
            report_count: manifest.report_count,
            file_count: manifest.file_count,
            database_readable: db_readable,
            message: if db_readable {
                "备份完整，数据库可正常解密读取。".to_string()
            } else {
                "备份结构完整，但数据库无法用当前主密码解密。".to_string()
            },
        }),
        Err(err) => Ok(BackupVerifyResult {
            valid: false,
            file_name,
            size,
            created_at: None,
            report_count: 0,
            file_count: 0,
            database_readable: false,
            message: err.message,
        }),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreOutcome {
    pub report_count: i64,
    pub file_count: i64,
    pub safety_copy: String,
    pub message: String,
}

#[tauri::command]
pub fn restore_backup(
    state: State<'_, Arc<AppState>>,
    backup_path: String,
) -> AppResult<RestoreOutcome> {
    let path = PathBuf::from(backup_path.trim());
    if !path.is_file() {
        return Err(AppError::validation("备份文件不存在，请重新选择。"));
    }
    let file_key = state.file_key()?;
    let db_key = state.db_key()?;
    let staging_root = state.staging_root();
    fs::create_dir_all(&staging_root)?;

    let staged = backup_service::stage_restore(&path, &file_key, &staging_root)?;

    if !connection::can_open(&staged.db_path, &db_key) {
        backup_service::cleanup_staging(&staged.staging_dir);
        return Err(AppError::crypto(
            "备份中的数据库无法用当前主密码解密，恢复已终止（原数据未被修改）。",
        ));
    }

    let data_dir = state.data_dir().to_path_buf();
    let db_path = state.db_path();
    let vault = state.vault_dir();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();

    // 关闭数据库连接，释放文件句柄。
    state.lock();

    let db_backup = data_dir.join(format!("healthtrace.db.bak-{stamp}"));
    let vault_backup = data_dir.join(format!("vault.bak-{stamp}"));

    let renamed_db = if db_path.exists() {
        match fs::rename(&db_path, &db_backup) {
            Ok(_) => true,
            Err(err) => {
                backup_service::cleanup_staging(&staged.staging_dir);
                return Err(AppError::io_err(format!("无法备份当前数据库：{err}")));
            }
        }
    } else {
        false
    };
    for suffix in ["db-wal", "db-shm"] {
        let p = db_path.with_extension(suffix);
        if p.exists() {
            let _ = fs::remove_file(p);
        }
    }
    if vault.exists() {
        let _ = fs::rename(&vault, &vault_backup);
    }
    fs::create_dir_all(&vault)?;

    let write_result = (|| -> AppResult<()> {
        fs::copy(&staged.db_path, &db_path)?;
        for entry in fs::read_dir(&staged.vault_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(), vault.join(entry.file_name()))?;
            }
        }
        Ok(())
    })();

    if let Err(err) = write_result {
        // 回滚到恢复前状态
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_dir_all(&vault);
        if renamed_db {
            let _ = fs::rename(&db_backup, &db_path);
        }
        if vault_backup.exists() {
            let _ = fs::rename(&vault_backup, &vault);
        }
        backup_service::cleanup_staging(&staged.staging_dir);
        return Err(err);
    }

    let conn = connection::open_encrypted(&db_path, &db_key)?;
    migrations::migrate(&conn)?;
    state.unlock(
        conn,
        DerivedKeys {
            db_key: db_key.clone(),
            file_key: file_key.clone(),
        },
    )?;

    backup_service::cleanup_staging(&staged.staging_dir);

    let _ = state.with_db(|conn| {
        backup_repo::insert(
            conn,
            &path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            &path.to_string_lossy(),
            fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(0),
            &utils::sha256_hex(&fs::read(&path).unwrap_or_default()),
            staged.manifest.includes_files,
            staged.manifest.report_count,
            staged.manifest.file_count,
            "restored",
            "manual",
        )
        .map(|_| ())
    });

    Ok(RestoreOutcome {
        report_count: staged.manifest.report_count,
        file_count: staged.manifest.file_count,
        safety_copy: db_backup.to_string_lossy().to_string(),
        message: format!(
            "恢复完成：{} 份报告、{} 个加密文件。恢复前的数据已备份为 {}。",
            staged.manifest.report_count,
            staged.manifest.file_count,
            db_backup.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        ),
    })
}
