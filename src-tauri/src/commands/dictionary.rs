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
