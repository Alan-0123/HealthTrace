//! 应用解锁 / 初始化 / 锁定相关命令。

use crate::database::{self, migrations, repository::config};
use crate::errors::{AppError, AppResult};
use crate::models::AppStatus;
use crate::security;
use crate::state::{AppState, KdfParams, MetaFile};
use crate::utils;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tauri::State;
use zeroize::Zeroizing;

struct StatusSnapshot {
    member_count: i64,
    report_count: i64,
    idle_minutes: i64,
    schema_version: i64,
    last_backup_at: Option<String>,
}

fn snapshot(state: &AppState) -> AppResult<StatusSnapshot> {
    state.with_db(|conn| {
        let member_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM family_member", [], |r| r.get(0))?;
        let report_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM medical_report", [], |r| r.get(0))?;
        let idle_minutes = config::get_int(conn, "auto_lock_minutes", 15)?;
        let schema_version: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let last_backup_at = conn
            .query_row(
                "SELECT created_at FROM backup_record ORDER BY created_at DESC LIMIT 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .ok()
            .and_then(|ms| {
                chrono::DateTime::from_timestamp_millis(ms)
                    .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
            });
        Ok(StatusSnapshot {
            member_count,
            report_count,
            idle_minutes,
            schema_version,
            last_backup_at,
        })
    })
}

pub fn build_status(state: &AppState, unlocked: bool, cipher_version: Option<String>) -> AppStatus {
    let mut status = AppStatus {
        initialized: state.initialized(),
        unlocked,
        cipher_version,
        schema_version: 0,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        data_dir: state.data_dir().to_string_lossy().to_string(),
        auto_lock_minutes: 15,
        member_count: None,
        report_count: None,
        last_backup_at: None,
        kdf_label: "Argon2id · m=64MiB, t=3, p=1".to_string(),
        encryption_label: "SQLCipher 4 + AES-256-GCM".to_string(),
    };
    if unlocked {
        if let Ok(snap) = snapshot(state) {
            status.member_count = Some(snap.member_count);
            status.report_count = Some(snap.report_count);
            status.auto_lock_minutes = snap.idle_minutes;
            status.schema_version = snap.schema_version;
            status.last_backup_at = snap.last_backup_at;
        }
    }
    status
}

#[tauri::command]
pub fn get_app_status(state: State<'_, Arc<AppState>>) -> AppResult<AppStatus> {
    let unlocked = state.is_unlocked();
    let cipher = database::connection::probe_cipher_version();
    Ok(build_status(state.inner(), unlocked, cipher))
}

/// 首次初始化：创建工作区目录、生成盐、创建 SQLCipher 数据库、执行迁移、写入元数据并解锁。
///
/// 抽成独立函数便于在集成测试中直接验证（不依赖 Tauri 运行时）。
pub fn initialize(state: &AppState, password: &str) -> AppResult<()> {
    if state.initialized() {
        return Err(AppError::already_initialized());
    }
    security::validate_password_strength(password)?;
    state.ensure_layout()?;

    let salt = security::new_salt();
    let keys = security::derive_keys(password, &salt)?;

    let db_path = state.db_path();
    let conn = database::open_encrypted(&db_path, &keys.db_key)?;
    migrations::migrate(&conn)?;

    let meta = MetaFile {
        app: "healthtrace".to_string(),
        format_version: 1,
        kdf: "argon2id".to_string(),
        kdf_params: KdfParams {
            m_cost: security::KDF_M_COST,
            t_cost: security::KDF_T_COST,
            p_cost: security::KDF_P_COST,
            output_len: security::KDF_OUTPUT_LEN,
        },
        salt: utils::base64_encode(&salt),
        created_at: utils::now_ms(),
    };
    if let Err(err) = state.write_meta(&meta) {
        // 元数据写入失败则回滚数据库文件，避免留下无法解锁的“孤儿”库。
        drop(conn);
        remove_db_files(&db_path);
        return Err(err);
    }

    let idle = config::get_int(&conn, "auto_lock_minutes", 15)?;
    state.set_idle_minutes(idle);
    state.unlock(conn, keys)
}

/// 使用主密码解锁（结构迁移幂等）。
///
/// 兼容旧库：解锁时不校验密码长度，仍可用历史上超过 8 位的密码打开数据库；
/// 新建/修改密码才受 8 位上限约束。
pub fn unlock_workspace(state: &AppState, password: &str) -> AppResult<()> {
    if !state.initialized() {
        return Err(AppError::not_initialized());
    }
    let meta = state.read_meta()?;
    let salt = utils::base64_decode(&meta.salt)?;
    let keys = security::derive_keys(password, &salt)?;

    let conn = database::open_encrypted(&state.db_path(), &keys.db_key)?;
    // 结构升级（幂等），保证旧版本数据可读。
    migrations::migrate(&conn)?;

    state.ensure_layout()?;
    let idle = config::get_int(&conn, "auto_lock_minutes", 15)?;
    state.set_idle_minutes(idle);
    state.unlock(conn, keys)
}

#[tauri::command]
pub fn init_database(state: State<'_, Arc<AppState>>, password: String) -> AppResult<AppStatus> {
    let password = Zeroizing::new(password);
    initialize(state.inner(), &password)?;
    let cipher = database::connection::probe_cipher_version();
    Ok(build_status(state.inner(), true, cipher))
}

#[tauri::command]
pub fn unlock_database(state: State<'_, Arc<AppState>>, password: String) -> AppResult<AppStatus> {
    let password = Zeroizing::new(password);
    unlock_workspace(state.inner(), &password)?;
    let cipher = database::connection::probe_cipher_version();
    Ok(build_status(state.inner(), true, cipher))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordChangeInput {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordChangeOutcome {
    pub file_count: i64,
    pub message: String,
}

/// 修改主密码：换密钥数据库 + 重新加密报告文件 + 更新盐 + 替换会话密钥。
///
/// 新密码需满足创建密码规则（8 位、至少两类字符）；旧库的长密码仍可用于验证当前密码。
pub fn change_workspace_password(
    state: &AppState,
    data: PasswordChangeInput,
) -> AppResult<PasswordChangeOutcome> {
    let current = Zeroizing::new(data.current_password);
    let new_password = Zeroizing::new(data.new_password);

    if current.trim().is_empty() {
        return Err(AppError::validation("请输入当前密码。"));
    }
    security::validate_password_strength(&new_password)?;

    let old_db_key = state.db_key()?;
    let old_file_key = state.file_key()?;
    let meta = state.read_meta()?;
    let old_salt = utils::base64_decode(&meta.salt)?;
    let current_keys = security::derive_keys(&current, &old_salt)?;
    if *current_keys.db_key != *old_db_key {
        return Err(AppError::new(
            "WRONG_PASSWORD",
            "当前密码错误，无法修改主密码。",
        ));
    }

    let new_salt = security::new_salt();
    let new_keys = security::derive_keys(&new_password, &new_salt)?;
    let vault = state.vault_dir();
    let staging = state
        .staging_root()
        .join(format!("pwd-change-{}", utils::new_id()));
    let backup = staging.join("backup");
    let encrypted = staging.join("encrypted");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&backup)?;
    fs::create_dir_all(&encrypted)?;

    // 1. 先在暂存目录用新密钥重加密全部报告密文（原文件不动）。
    let file_names = crate::services::file_service::reencrypt_vault_to(
        &vault,
        &old_file_key,
        &new_keys.file_key,
        &encrypted,
    )?;
    // 2. 备份原密文，供任一步失败时回滚。
    let backed = crate::services::file_service::copy_vault_to(&vault, &backup)?;
    if backed != file_names.len() as i64 {
        let _ = fs::remove_dir_all(&staging);
        return Err(AppError::internal("报告文件备份不完整，已中止修改密码。"));
    }

    let mut new_meta = meta.clone();
    new_meta.salt = utils::base64_encode(&new_salt);

    let result = state.with_db(|conn| {
        // 3. 数据库换密钥
        database::connection::rekey(conn, &new_keys.db_key)?;
        // 4. 更新公开盐（元数据文件）
        if let Err(err) = state.write_meta(&new_meta) {
            let _ = database::connection::rekey(conn, &old_db_key);
            return Err(err);
        }
        // 5. 原子替换报告密文；任一份失败则完整回滚。
        for name in &file_names {
            let src = encrypted.join(name);
            let dst = vault.join(name);
            if let Err(err) = fs::rename(&src, &dst) {
                let _ = crate::services::file_service::copy_vault_to(&backup, &vault);
                let _ = state.write_meta(&meta);
                let _ = database::connection::rekey(conn, &old_db_key);
                return Err(AppError::io_err(format!("更新加密报告文件失败：{err}")));
            }
        }
        Ok(())
    });

    if let Err(err) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    // 6. 会话保持解锁，但换成新密钥；其它窗口需重新解锁。
    state.replace_keys(new_keys)?;
    let _ = fs::remove_dir_all(&staging);

    let count = file_names.len();
    Ok(PasswordChangeOutcome {
        file_count: count as i64,
        message: format!(
            "主密码已修改，当前会话保持解锁；共重新加密 {count} 个报告文件。修改前创建的备份仍需使用旧密码恢复。"
        ),
    })
}

#[tauri::command]
pub fn change_password(
    state: State<'_, Arc<AppState>>,
    data: PasswordChangeInput,
) -> AppResult<PasswordChangeOutcome> {
    change_workspace_password(state.inner(), data)
}

#[tauri::command]
pub fn lock_database(state: State<'_, Arc<AppState>>) -> AppResult<()> {
    state.lock();
    Ok(())
}

#[tauri::command]
pub fn set_auto_lock(state: State<'_, Arc<AppState>>, minutes: i64) -> AppResult<i64> {
    if !(1..=240).contains(&minutes) {
        return Err(AppError::validation("自动锁定时间需在 1 到 240 分钟之间。"));
    }
    state.with_db(|conn| config::set(conn, "auto_lock_minutes", &minutes.to_string()))?;
    state.set_idle_minutes(minutes);
    Ok(minutes)
}

fn remove_db_files(db_path: &Path) {
    for candidate in [
        db_path.to_path_buf(),
        db_path.with_extension("db-wal"),
        db_path.with_extension("db-shm"),
    ] {
        let _ = std::fs::remove_file(candidate);
    }
}
