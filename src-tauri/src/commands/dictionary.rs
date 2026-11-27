//! 检测项目字典命令。

use crate::database::repository::dictionary;
use crate::errors::AppResult;
use crate::models::{
    ExamCategory, ExamCategoryInput, ExamCategoryUpdate, ExamItem, ExamItemInput, ExamItemPatch,
};
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn get_exam_categories(state: State<'_, Arc<AppState>>) -> AppResult<Vec<ExamCategory>> {
    state.with_db(|conn| dictionary::categories(conn))
}

#[tauri::command]
pub fn get_exam_items(
    state: State<'_, Arc<AppState>>,
    category_id: Option<String>,
) -> AppResult<Vec<ExamItem>> {
    let category_id = category_id.filter(|v| !v.trim().is_empty());
    state.with_db(|conn| dictionary::items(conn, category_id.as_deref()))
}

#[tauri::command]
pub fn create_exam_item(
    state: State<'_, Arc<AppState>>,
    data: ExamItemInput,
) -> AppResult<ExamItem> {
    state.with_db(|conn| dictionary::create_item(conn, &data))
}

#[tauri::command]
pub fn update_exam_item(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    data: ExamItemPatch,
) -> AppResult<ExamItem> {
    state.with_db(|conn| dictionary::update_item(conn, &item_id, &data))
}

#[tauri::command]
pub fn delete_exam_item(state: State<'_, Arc<AppState>>, item_id: String) -> AppResult<()> {
    state.with_db(|conn| dictionary::delete_item(conn, &item_id))
}

#[tauri::command]
pub fn create_exam_category(
    state: State<'_, Arc<AppState>>,
    data: ExamCategoryInput,
) -> AppResult<ExamCategory> {
    state.with_db(|conn| dictionary::create_category(conn, &data))
}

#[tauri::command]
pub fn update_exam_category(
    state: State<'_, Arc<AppState>>,
    category_id: String,
    data: ExamCategoryUpdate,
) -> AppResult<ExamCategory> {
    state.with_db(|conn| dictionary::update_category(conn, &category_id, &data))
}

#[tauri::command]
pub fn delete_exam_category(
    state: State<'_, Arc<AppState>>,
    category_id: String,
) -> AppResult<()> {
    state.with_db(|conn| dictionary::delete_category(conn, &category_id))
}

/// 导出检查字典到用户选择的文件（JSON / CSV）。
#[tauri::command]
pub fn export_dictionary(
    state: State<'_, Arc<AppState>>,
    target: String,
    format: String,
) -> AppResult<usize> {
    state.with_db(|conn| crate::services::dictionary_io::export_dictionary(conn, &target, &format))
}

/// 预览字典导入文件：返回分类/项目数量与冲突列表，不写库。
#[tauri::command]
pub fn preview_dictionary_import(path: String) -> AppResult<crate::services::dictionary_io::ImportPreview> {
    crate::services::dictionary_io::preview_import(&path)
}

/// 导入检查字典：事务内合并，失败自动回滚。
#[tauri::command]
pub fn import_dictionary(
    state: State<'_, Arc<AppState>>,
    path: String,
    strategy: crate::services::dictionary_io::ConflictStrategy,
) -> AppResult<crate::services::dictionary_io::ImportResult> {
    let (data, _, _) = crate::services::dictionary_io::parse_import(&path)?;
    state.with_db(|conn| {
        let tx = conn.unchecked_transaction()?;
        let result = crate::services::dictionary_io::import_dictionary(&tx, &data, &strategy)?;
        tx.commit()?;
        Ok(result)
    })
}
