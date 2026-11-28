//! 康迹 HealthTrace —— 本地加密家庭体检报告管理系统（Rust 侧入口）。
//!
//! 分层：commands（IPC） → services（业务） → database/repository（存储） → SQLCipher。

pub mod commands;
pub mod database;
pub mod errors;
pub mod models;
pub mod security;
pub mod services;
pub mod state;
pub mod utils;

use state::AppState;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // 单实例插件必须最先注册：重复启动时回调运行在已有实例中，
        // 第二个进程由插件自动退出；只提示并聚焦已有窗口，不再创建新窗口。
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            app.dialog()
                .message("软件已启动，请勿重复启动")
                .title("康迹 HealthTrace")
                .show(|_| {});
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let state = Arc::new(AppState::new(data_dir));
            state.ensure_layout()?;
            app.manage(state.clone());

            // 自动锁定守护线程：超时后关闭连接并清零密钥，再通知前端回到解锁页。
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(10));
                if state.enforce_idle_lock() {
                    let _ = handle.emit("ht://locked", "idle-timeout");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // 认证与锁定
            commands::auth::get_app_status,
            commands::auth::init_database,
            commands::auth::unlock_database,
            commands::auth::lock_database,
            commands::auth::set_auto_lock,
            commands::auth::change_password,
            // 家庭成员
            commands::member::get_family_members,
            commands::member::create_family_member,
            commands::member::update_family_member,
            commands::member::delete_family_member,
            // 报告
            commands::report::get_report_list,
            commands::report::get_report_detail,
            commands::report::update_report,
            commands::report::set_report_category,
            commands::report::delete_report,
            commands::report::get_report_file,
            commands::report::get_report_filter_options,
            commands::report::export_exam_details,
            commands::report::get_exam_export_payload,
            commands::report::write_export_file,
            // 导入与复核
            commands::import::import_medical_report,
            commands::import::get_import_jobs,
            commands::import::delete_import_job,
            commands::import::get_ocr_availability,
            commands::review::get_candidate,
            commands::review::rematch_candidate_items,
            commands::review::get_candidate_file,
            commands::review::get_pending_candidates,
            commands::review::update_candidate_header,
            commands::review::update_candidate_item,
            commands::review::add_candidate_item,
            commands::review::delete_candidate_item,
            commands::review::set_candidate_item_confirmed,
            commands::review::confirm_candidate,
            commands::review::discard_candidate,
            // 字典
            commands::dictionary::get_exam_categories,
            commands::dictionary::get_exam_items,
            commands::dictionary::create_exam_item,
            commands::dictionary::update_exam_item,
            commands::dictionary::delete_exam_item,
            commands::dictionary::create_exam_category,
            commands::dictionary::update_exam_category,
            commands::dictionary::delete_exam_category,
            commands::dictionary::export_dictionary,
            commands::dictionary::preview_dictionary_import,
            commands::dictionary::import_dictionary,
            // 统计与异常
            commands::statistics::get_dashboard_summary,
            commands::statistics::get_indicator_options,
            commands::statistics::get_indicator_trend,
            commands::statistics::get_stats_overview,
            commands::statistics::get_health_archive,
            commands::statistics::get_reminders,
            commands::statistics::create_reminder,
            commands::statistics::delete_reminder,
            commands::statistics::get_abnormal_list,
            commands::statistics::get_abnormal_detail,
            // 备份与设置
            commands::backup::get_backup_status,
            commands::backup::get_backup_records,
            commands::backup::create_backup,
            commands::backup::verify_backup,
            commands::backup::restore_backup,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::export_plain_copy,
            commands::settings::get_report_type_preference,
            commands::settings::set_report_type_preference,
        ])
        .run(tauri::generate_context!())
        .expect("康迹 HealthTrace 启动失败");
}
