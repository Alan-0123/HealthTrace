//! OCR 候选数据复核命令。
//!
//! 铁律：候选项目只有在被确认后才会写入 `examination_result`，用户未确认的数据永不进入正式结果。

use crate::database::repository::{
    candidate as cand_repo, member as member_repo, report as report_repo,
};
use crate::errors::{AppError, AppResult};
use crate::models::{
    CandidateHeaderInput, CandidateItem, CandidateItemInput, CandidateItemPatch, ConfirmOutcome,
    ReportCandidate,
};
use crate::services::file_service;
use crate::state::AppState;
use crate::utils;
use std::sync::Arc;
use tauri::State;

/// 复核页报告头校验：检查日期兼容历史 date-only，检查类型只允许三类枚举。
fn validate_header(header: &CandidateHeaderInput) -> AppResult<()> {
    if let Some(date) = header.examination_date.as_deref().filter(|d| !d.trim().is_empty()) {
        if !utils::is_valid_exam_date(date) {
            return Err(AppError::validation(
                "检查日期格式应为 YYYY-MM-DD 或 YYYY-MM-DD HH:mm:ss。",
            ));
        }
    }
    if let Some(name) = header.report_name.as_deref() {
        if name.trim().is_empty() {
            return Err(AppError::validation("报告名称不能为空。"));
        }
    }
    if let Some(kind) = header.report_type.as_deref().filter(|v| !v.trim().is_empty()) {
        if !utils::is_report_type(kind) {
            return Err(AppError::validation(utils::report_type_hint()));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_candidate(
    state: State<'_, Arc<AppState>>,
    candidate_id: String,
) -> AppResult<ReportCandidate> {
    state.with_db(|conn| cand_repo::get_candidate(conn, &candidate_id))
}

/// 字典新增/更新后重新匹配未命中项目，并返回最新候选数据（含 standardItemId）。
#[tauri::command]
pub fn rematch_candidate_items(
    state: State<'_, Arc<AppState>>,
    candidate_id: String,
) -> AppResult<ReportCandidate> {
    state.with_db(|conn| {
        cand_repo::rematch_unmatched_items(conn, &candidate_id)?;
        cand_repo::get_candidate(conn, &candidate_id)
    })
}

#[tauri::command]
pub fn get_pending_candidates(
    state: State<'_, Arc<AppState>>,
    member_id: Option<String>,
) -> AppResult<Vec<ReportCandidate>> {
    state.with_db(|conn| cand_repo::list_candidates(conn, member_id.as_deref(), Some("reviewing")))
}

#[tauri::command]
pub fn update_candidate_header(
    state: State<'_, Arc<AppState>>,
    candidate_id: String,
    data: CandidateHeaderInput,
) -> AppResult<ReportCandidate> {
    validate_header(&data)?;
    state.with_db(|conn| {
        cand_repo::update_header(
            conn,
            &candidate_id,
            data.report_name.as_deref(),
            data.hospital_name.as_deref(),
            data.report_type.as_deref(),
            data.examination_date.as_deref(),
        )?;
        cand_repo::get_candidate(conn, &candidate_id)
    })
}

#[tauri::command]
pub fn update_candidate_item(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    data: CandidateItemPatch,
) -> AppResult<CandidateItem> {
    if let Some(name) = data.item_name.as_deref() {
        if name.trim().is_empty() {
            return Err(AppError::validation("检测项目名称不能为空。"));
        }
    }
    state.with_db(|conn| {
        cand_repo::update_item(conn, &item_id, &data)?;
        cand_repo::get_item(conn, &item_id)
    })
}

#[tauri::command]
pub fn add_candidate_item(
    state: State<'_, Arc<AppState>>,
    candidate_id: String,
    data: CandidateItemInput,
) -> AppResult<CandidateItem> {
    if data.result_text.trim().is_empty() {
        return Err(AppError::validation("检测结果不能为空。"));
    }
    // 补充项目必须挂字典：要么直接选用已有项目，要么先新增字典项目再补充。
    let dictionary_item_id = data
        .dictionary_item_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            AppError::validation("请从检查字典中选择项目；字典中没有时，请先新增字典项目。")
        })?;

    state.with_db(|conn| {
        // 以字典标准名为准，避免人工输入与字典口径不一致。
        let dict_item = crate::database::repository::dictionary::get_item(conn, dictionary_item_id)?;
        let mut input = data.clone();
        input.item_name = dict_item.standard_name;
        if input.item_code.as_deref().map(str::trim).unwrap_or("").is_empty() {
            input.item_code = dict_item.abbreviation.clone();
        }
        if input.unit.as_deref().map(str::trim).unwrap_or("").is_empty() {
            input.unit = dict_item.default_unit.clone();
        }

        let seq: i64 = conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM report_candidate_item WHERE candidate_id = ?1",
            [&candidate_id],
            |r| r.get(0),
        )?;
        let id = cand_repo::add_item(
            conn,
            &candidate_id,
            &input,
            seq,
            0.0,
            Some(dictionary_item_id),
        )?;
        cand_repo::update_item(
            conn,
            &id,
            &CandidateItemPatch {
                item_name: None,
                item_code: None,
                result_text: None,
                unit: None,
                reference_min: None,
                reference_max: None,
                reference_text: None,
                page_no: None,
                remark: None,
                confirmed: Some(true),
            },
        )?;
        let candidate = cand_repo::get_candidate(conn, &candidate_id)?;
        candidate
            .items
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| AppError::internal("新增项目后回读失败。"))
    })
}

#[tauri::command]
pub fn delete_candidate_item(state: State<'_, Arc<AppState>>, item_id: String) -> AppResult<()> {
    state.with_db(|conn| cand_repo::delete_item(conn, &item_id))
}

#[tauri::command]
pub fn set_candidate_item_confirmed(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    confirmed: bool,
) -> AppResult<()> {
    state.with_db(|conn| {
        cand_repo::update_item(
            conn,
            &item_id,
            &CandidateItemPatch {
                item_name: None,
                item_code: None,
                result_text: None,
                unit: None,
                reference_min: None,
                reference_max: None,
                reference_text: None,
                page_no: None,
                remark: None,
                confirmed: Some(confirmed),
            },
        )
    })
}

/// 全部确认并保存为正式报告（同时建立报告文件关联）。
#[tauri::command]
pub fn confirm_candidate(
    state: State<'_, Arc<AppState>>,
    candidate_id: String,
    header: Option<CandidateHeaderInput>,
) -> AppResult<ConfirmOutcome> {
    let vault = state.vault_dir();
    state.with_db(|conn| {
        let candidate = cand_repo::get_candidate(conn, &candidate_id)?;
        if candidate.status != "reviewing" {
            return Err(AppError::conflict("该候选数据已处理，无法重复确认。"));
        }
        member_repo::get_or_err(conn, &candidate.member_id)?;

        if let Some(h) = &header {
            validate_header(h)?;
            cand_repo::update_header(
                conn,
                &candidate_id,
                h.report_name.as_deref(),
                h.hospital_name.as_deref(),
                h.report_type.as_deref(),
                h.examination_date.as_deref(),
            )?;
        }

        let item_count = cand_repo::count_items(conn, &candidate_id)?;
        if item_count == 0 {
            return Err(AppError::validation(
                "候选项目为空，请先补充检测项目再保存。",
            ));
        }

        // 报告级分类先按候选行已绑定的字典项目推导，用户在详情中可随时改选。
        let category_id = cand_repo::infer_category_id(conn, &candidate_id)?;

        let job_info = match candidate.job_id.as_deref() {
            Some(job_id) => cand_repo::job_file_info(conn, job_id)?,
            None => None,
        };

        if let Some(hash) = job_info.as_ref().and_then(|j| j.source_hash.clone()) {
            if let Some(existing) = report_repo::find_by_hash(conn, &candidate.member_id, &hash)? {
                return Err(AppError::conflict(format!(
                    "该报告已存在（报告 ID：{existing}），无需重复保存。"
                )));
            }
        }

        let tx = conn.unchecked_transaction()?;
        cand_repo::confirm_all_items(&tx, &candidate_id)?;
        let candidate = cand_repo::get_candidate(&tx, &candidate_id)?;

        let report_id = report_repo::create(
            &tx,
            &report_repo::NewReport {
                member_id: &candidate.member_id,
                report_name: &candidate.report_name,
                hospital_name: candidate.hospital_name.clone(),
                report_type: candidate.report_type.clone(),
                examination_date: candidate.examination_date.clone(),
                file_hash: job_info.as_ref().and_then(|j| j.source_hash.clone()),
                category_id: category_id.as_deref(),
                import_status: "completed",
                review_status: "confirmed",
            },
        )?;

        if let Some(job) = &job_info {
            if !job.encrypted_path.is_empty() {
                let path = file_service::resolve_in_vault(&vault, &job.encrypted_path)?;
                let cipher = std::fs::read(&path)?;
                report_repo::attach_file(
                    &tx,
                    &report_id,
                    &utils::new_id(),
                    &job.source_filename,
                    &job.encrypted_path,
                    &utils::sha256_hex(&cipher),
                    &job.file_type,
                    cipher.len() as i64,
                )?;
            }
        }

        let (saved, abnormal) = cand_repo::flush_confirmed_items(
            &tx,
            &candidate_id,
            &candidate.member_id,
            &report_id,
            candidate.examination_date.as_deref(),
        )?;

        tx.execute(
            "UPDATE report_candidate SET status = 'confirmed', report_id = ?1, updated_at = ?2
             WHERE id = ?3",
            rusqlite::params![report_id, utils::now_ms(), candidate_id],
        )?;
        if let Some(job_id) = candidate.job_id.as_deref() {
            cand_repo::update_job(
                &tx,
                job_id,
                &cand_repo::JobPatch {
                    status: Some("succeeded"),
                    progress: Some(100),
                    engine: None,
                    error_message: None,
                    candidate_id: None,
                    report_id: Some(&report_id),
                    raw_text: None,
                },
            )?;
        }
        tx.commit()?;

        Ok(ConfirmOutcome {
            report_id,
            result_count: saved,
            abnormal_count: abnormal,
        })
    })
}

/// 受控解密候选数据的原始文件（复核页左侧预览用，尚未生成正式报告）。
#[tauri::command]
pub fn get_candidate_file(
    state: State<'_, Arc<AppState>>,
    candidate_id: String,
) -> AppResult<crate::models::ReportFilePayload> {
    let vault = state.vault_dir();
    let file_key = state.file_key()?;
    let info = state.with_db(|conn| {
        let candidate = cand_repo::get_candidate(conn, &candidate_id)?;
        let job_id = candidate
            .job_id
            .ok_or_else(|| AppError::not_found("该候选数据没有关联的原始文件。"))?;
        let job = cand_repo::job_file_info(conn, &job_id)?
            .ok_or_else(|| AppError::not_found("原始文件记录缺失。"))?;
        if job.encrypted_path.is_empty() {
            return Err(AppError::not_found("该候选数据没有关联的原始文件。"));
        }
        Ok((job.encrypted_path, job.source_filename, job.file_type))
    })?;

    let plain = file_service::load_decrypted(&vault, &file_key, &info.0)?;
    Ok(crate::models::ReportFilePayload {
        filename: info.1,
        file_type: info.2,
        size: plain.len() as i64,
        data_base64: utils::base64_encode(&plain),
    })
}

/// 丢弃候选数据：直接删除候选项目、导入任务记录与加密原始文件，不保留“已丢弃”记录。
#[tauri::command]
pub fn discard_candidate(state: State<'_, Arc<AppState>>, candidate_id: String) -> AppResult<()> {
    let vault = state.vault_dir();
    let encrypted_path = state.with_db(|conn| {
        let candidate = cand_repo::get_candidate(conn, &candidate_id)?;
        if candidate.status == "confirmed" {
            return Err(AppError::conflict("已确认的候选数据不能丢弃。"));
        }
        let tx = conn.unchecked_transaction()?;
        let path = if let Some(job_id) = candidate.job_id.as_deref() {
            cand_repo::delete_job(&tx, job_id)?
        } else {
            let job = cand_repo::job_file_info_by_candidate(&tx, &candidate_id)?;
            cand_repo::delete_candidate_cascade(&tx, &candidate_id)?;
            job.map(|j| j.encrypted_path).filter(|p| !p.is_empty())
        };
        tx.commit()?;
        Ok(path)
    })?;
    if let Some(rel) = encrypted_path {
        let _ = file_service::remove(&vault, &rel);
    }
    Ok(())
}
