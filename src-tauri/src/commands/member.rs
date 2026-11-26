//! 家庭成员管理命令。成员是所有数据的隔离边界。

use crate::database::repository::member as repo;
use crate::errors::{AppError, AppResult};
use crate::models::{FamilyMember, MemberInput};
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteMemberResult {
    pub deleted_reports: i64,
    pub deleted_files: i64,
}

/// 内部辅助：取成员显示名，失败时回退为中性文案。
pub fn display_name(conn: &rusqlite::Connection, member_id: &str) -> String {
    conn.query_row(
        "SELECT name FROM family_member WHERE id = ?1",
        [member_id],
        |row| row.get::<_, String>(0),
    )
    .unwrap_or_else(|_| "当前成员".to_string())
}

#[tauri::command]
pub fn get_family_members(state: State<'_, Arc<AppState>>) -> AppResult<Vec<FamilyMember>> {
    state.with_db(|conn| repo::list(conn))
}

#[tauri::command]
pub fn create_family_member(
    state: State<'_, Arc<AppState>>,
    data: MemberInput,
) -> AppResult<FamilyMember> {
    state.with_db(|conn| repo::create(conn, &data))
}

#[tauri::command]
pub fn update_family_member(
    state: State<'_, Arc<AppState>>,
    member_id: String,
    data: MemberInput,
) -> AppResult<FamilyMember> {
    state.with_db(|conn| repo::update(conn, &member_id, &data))
}

/// 删除成员。存在报告时必须显式选择是否一并删除，绝不静默丢弃数据。
#[tauri::command]
pub fn delete_family_member(
    state: State<'_, Arc<AppState>>,
    member_id: String,
    delete_reports: bool,
) -> AppResult<DeleteMemberResult> {
    let vault = state.vault_dir();
    let mut file_paths: Vec<String> = Vec::new();
    let mut deleted_reports = 0i64;

    state.with_db(|conn| {
        repo::get_or_err(conn, &member_id)?;
        let count = repo::report_count(conn, &member_id)?;
        if count > 0 && !delete_reports {
            return Err(AppError::validation(format!(
                "该成员下仍有 {count} 份报告。请先删除报告，或选择一并删除报告及原始文件。"
            )));
        }
        file_paths = repo::report_file_paths(conn, &member_id)?;
        let tx = conn.unchecked_transaction()?;
        if count > 0 {
            // medical_report.member_id 为 RESTRICT，需先删除报告（级联删除检测结果与文件行）。
            tx.execute("DELETE FROM medical_report WHERE member_id = ?1", [&member_id])?;
        }
        tx.execute("DELETE FROM family_member WHERE id = ?1", [&member_id])?;
        tx.commit()?;
        deleted_reports = count;
        Ok(())
    })?;

    let mut deleted_files = 0i64;
    for rel in &file_paths {
        if crate::services::file_service::remove(&vault, rel).is_ok() {
            deleted_files += 1;
        }
    }

    Ok(DeleteMemberResult {
        deleted_reports,
        deleted_files,
    })
}
