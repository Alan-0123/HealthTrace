//! 系统设置命令（仅非敏感配置）。

use crate::database::repository::config;
use crate::errors::{AppError, AppResult};
use crate::models::{AppSettings, SettingsPatch};
use crate::services::export_service;
use crate::state::AppState;
use std::path::Path;
use std::sync::Arc;
use tauri::State;
use zeroize::Zeroizing;

fn load(state: &AppState, conn: &rusqlite::Connection) -> AppResult<AppSettings> {
    let auto_lock = config::get_int(conn, "auto_lock_minutes", 15)?;
    let ui_font_scale = config::get_int(conn, "ui_font_scale", 100)?.clamp(90, 130);
    let ui_theme = config::get(conn, "ui_theme")?
        .filter(|v| matches!(v.as_str(), "light" | "dark" | "system"))
        .unwrap_or_else(|| "light".to_string());
    let backup_dir = config::get(conn, "backup_dir")?
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| state.default_backup_dir().to_string_lossy().to_string());
    let auto_backup_mode = config::get(conn, "auto_backup_mode")?
        .filter(|v| matches!(v.as_str(), "off" | "on_exit" | "weekly" | "monthly"))
        .unwrap_or_else(|| "off".to_string());
    let auto_backup_keep = config::get_int(conn, "auto_backup_keep", 5)?.clamp(1, 20);
    let auto_backup_include_files =
        config::get_int(conn, "auto_backup_include_files", 1)? != 0;
    let close_behavior = config::get(conn, "close_behavior")?
        .filter(|v| matches!(v.as_str(), "exit" | "minimize_to_tray"))
        .unwrap_or_else(|| "exit".to_string());
    let schema_version: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let cipher_version = crate::database::connection::probe_cipher_version();
    Ok(AppSettings {
        auto_lock_minutes: auto_lock,
        ui_font_scale,
        ui_theme,
        backup_dir,
        auto_backup_mode,
        auto_backup_keep,
        auto_backup_include_files,
        close_behavior,
        data_dir: state.data_dir().to_string_lossy().to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        encryption_label: crate::security::encryption_label(cipher_version.as_deref()),
        cipher_version,
        schema_version,
        kdf_label: crate::security::kdf_label(),
        offline_guarantee: true,
    })
}

#[tauri::command]
pub fn get_settings(state: State<'_, Arc<AppState>>) -> AppResult<AppSettings> {
    let st = state.inner().clone();
    state.with_db(move |conn| load(&st, conn))
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, Arc<AppState>>,
    patch: SettingsPatch,
) -> AppResult<AppSettings> {
    let st = state.inner().clone();
    if let Some(minutes) = patch.auto_lock_minutes {
        if !(1..=240).contains(&minutes) {
            return Err(AppError::validation("自动锁定时间需在 1 到 240 分钟之间。"));
        }
        state.with_db(|conn| config::set(conn, "auto_lock_minutes", &minutes.to_string()))?;
        state.set_idle_minutes(minutes);
    }

    if let Some(scale) = patch.ui_font_scale {
        if !(90..=130).contains(&scale) || scale % 10 != 0 {
            return Err(AppError::validation("界面字号需在 90% 到 130% 之间，按 10% 递增。"));
        }
        state.with_db(|conn| config::set(conn, "ui_font_scale", &scale.to_string()))?;
    }

    if let Some(theme) = patch.ui_theme.as_deref() {
        if !matches!(theme, "light" | "dark" | "system") {
            return Err(AppError::validation("界面主题只能选择：浅色、深色、跟随系统。"));
        }
        state.with_db(|conn| config::set(conn, "ui_theme", theme))?;
    }

    if let Some(dir) = patch.backup_dir.as_deref() {
        let dir = dir.trim();
        if dir.is_empty() {
            return Err(AppError::validation("备份目录不能为空。"));
        }
        let path = Path::new(dir);
        std::fs::create_dir_all(path)
            .map_err(|e| AppError::io_err(format!("无法创建备份目录：{e}")))?;
        // 可写性验证：写入并删除一个探针文件。
        let probe = path.join(".healthtrace-write-test");
        std::fs::write(&probe, b"ok")
            .map_err(|e| AppError::io_err(format!("备份目录不可写：{e}")))?;
        let _ = std::fs::remove_file(&probe);
        state.with_db(|conn| config::set(conn, "backup_dir", dir))?;
    }

    if let Some(mode) = patch.auto_backup_mode.as_deref() {
        if !matches!(mode, "off" | "on_exit" | "weekly" | "monthly") {
            return Err(AppError::validation(
                "自动备份时机只能选择：关闭 / 退出时 / 每周 / 每月。",
            ));
        }
        state.with_db(|conn| config::set(conn, "auto_backup_mode", mode))?;
    }

    if let Some(keep) = patch.auto_backup_keep {
        if !(1..=20).contains(&keep) {
            return Err(AppError::validation("自动备份保留份数需在 1 到 20 之间。"));
        }
        state.with_db(|conn| config::set(conn, "auto_backup_keep", &keep.to_string()))?;
    }

    if let Some(include) = patch.auto_backup_include_files {
        state.with_db(|conn| {
            config::set(conn, "auto_backup_include_files", if include { "1" } else { "0" })
        })?;
    }

    if let Some(behavior) = patch.close_behavior.as_deref() {
        if !matches!(behavior, "exit" | "minimize_to_tray") {
            return Err(AppError::validation("关闭窗口行为只能选择：退出 / 最小化到托盘。"));
        }
        state.with_db(|conn| config::set(conn, "close_behavior", behavior))?;
    }

    state.with_db(move |conn| load(&st, conn))
}

/// 导出未加密的明文 SQLite 副本，供 Navicat 等第三方工具查看。
///
/// 要求当前处于解锁状态，并校验用户再次输入的主密码；导出路径由调用方指定，
/// 服务层禁止写入数据目录。返回导出的数据库对象数量用于确认完整性。
#[tauri::command]
pub fn export_plain_copy(
    state: State<'_, Arc<AppState>>,
    password: String,
    out_path: String,
) -> AppResult<i64> {
    // 锁定状态下拒绝导出（with_db 会检查空闲锁定与会话有效性）。
    state.with_db(|_| Ok(()))?;

    let password = Zeroizing::new(password);
    if password.is_empty() {
        return Err(AppError::validation("请输入当前主密码以确认导出。"));
    }
    let target = Path::new(&out_path);
    export_service::export_plain_copy(state.data_dir(), &password, target)
}

/// 读取「检查类型」偏好：导入页与复核页共用同一份值，实现双向同步。
///
/// 存于 `system_config` 的 `default_report_type`，非法值回退为检验报告。
#[tauri::command]
pub fn get_report_type_preference(state: State<'_, Arc<AppState>>) -> AppResult<String> {
    state.with_db(|conn| {
        Ok(config::get(conn, "default_report_type")?
            .filter(|v| crate::utils::is_report_type(v))
            .unwrap_or_else(|| "检验报告".to_string()))
    })
}

/// 写入「检查类型」偏好，供另一页面读取同步。
#[tauri::command]
pub fn set_report_type_preference(
    state: State<'_, Arc<AppState>>,
    report_type: String,
) -> AppResult<String> {
    let normalized = crate::utils::normalize_report_type(Some(&report_type)).to_string();
    state.with_db(|conn| {
        config::set(conn, "default_report_type", &normalized)?;
        Ok(normalized.clone())
    })
}
