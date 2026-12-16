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
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

/// 退出前执行"退出时自动备份"；仅当模式为 on_exit 且处于解锁状态时生效。
fn run_exit_backup(state: &Arc<AppState>) {
    let mode = state
        .with_db(|conn| {
            Ok(crate::database::repository::config::get(conn, "auto_backup_mode")?
                .unwrap_or_else(|| "off".to_string()))
        })
        .unwrap_or_else(|_| "off".to_string());
    if mode == "on_exit" {
        let _ = commands::backup::run_auto_backup(state);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // 单实例插件必须最先注册：重复启动时回调运行在已有实例中，
        // 第二个进程由插件自动退出；只提示并聚焦已有窗口，不再创建新窗口。
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                // 窗口可能处于最小化到托盘后的隐藏状态，需先 show 再聚焦。
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            app.dialog()
                .message("软件已启动，请勿重复启动")
                .title("康迹 HealthTrace")
                .show(|_| {});
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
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
            {
                let handle = app.handle().clone();
                let st = state.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(10));
                    if st.enforce_idle_lock() {
                        let _ = handle.emit("ht://locked", "idle-timeout");
                    }
                });
            }

            // 定时备份守护线程：每分钟检查每周/每月备份是否到期。
            {
                let st = state.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                    if commands::backup::scheduled_backup_due(&st) {
                        let _ = commands::backup::run_auto_backup(&st);
                    }
                });
            }

            // 全局快捷键 Ctrl+L：立即锁定（锁定态下同样有效，不依赖数据库会话）。
            {
                let st = state.clone();
                let handle = app.handle().clone();
                app.global_shortcut()
                    .on_shortcut("Ctrl+L", move |_app: &tauri::AppHandle, _s: &Shortcut, event: ShortcutEvent| {
                        if event.state == ShortcutState::Pressed {
                            st.lock();
                            let _ = handle.emit("ht://locked", "shortcut");
                        }
                    })?;
            }

            // 托盘图标：左键显示窗口，右键菜单含"显示窗口"与"退出"。
            // 托盘需长期存活，用 app.manage 持有，避免 setup 结束后被 drop 移除。
            {
                let show_item = MenuItem::with_id(app, "tray_show", "显示窗口", true, None::<&str>)?;
                let quit_item = MenuItem::with_id(app, "tray_quit", "退出康迹", true, None::<&str>)?;
                let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;
                let tray_state = state.clone();
                let tray = TrayIconBuilder::with_id("main-tray")
                    .icon(app.default_window_icon().cloned().expect("应用图标缺失"))
                    .menu(&tray_menu)
                    .show_menu_on_left_click(false)
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            if let Some(window) = tray.app_handle().get_webview_window("main") {
                                let _ = window.show();
                                let _ = window.unminimize();
                                let _ = window.set_focus();
                            }
                        }
                    })
                    .on_menu_event(move |app, event| match event.id().as_ref() {
                        "tray_show" => {
                            if let Some(window) = app.get_webview_window("main") {
                                let _ = window.show();
                                let _ = window.unminimize();
                                let _ = window.set_focus();
                            }
                        }
                        "tray_quit" => {
                            run_exit_backup(&tray_state);
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .build(app)?;
                app.manage(tray);
            }

            // 关闭窗口行为：exit 直接退出（退出前按 mode 备份）；minimize_to_tray 隐藏到托盘。
            if let Some(window) = app.get_webview_window("main") {
                let close_state = state.clone();
                let close_handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        let behavior = close_state
                            .with_db(|conn| {
                                Ok(crate::database::repository::config::get(conn, "close_behavior")?
                                    .unwrap_or_else(|| "exit".to_string()))
                            })
                            .unwrap_or_else(|_| "exit".to_string());
                        if behavior == "minimize_to_tray" {
                            api.prevent_close();
                            if let Some(w) = close_handle.get_webview_window("main") {
                                let _ = w.hide();
                            }
                        } else {
                            run_exit_backup(&close_state);
                        }
                    }
                });
            }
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
            commands::backup::delete_backup,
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
