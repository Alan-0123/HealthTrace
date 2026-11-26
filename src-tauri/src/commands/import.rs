//! 报告导入命令：读取文件 → 加密落盘 → 文本/OCR 提取 → 生成候选数据（待人工复核）。

use crate::database::repository::{candidate as cand_repo, dictionary, member as member_repo};
use crate::errors::{AppError, AppResult};
use crate::models::{CandidateItemInput, ImportOutcome};
use crate::services::parser::ParsedReport;
use crate::services::{file_service, ocr_service, parser, pdf_service};
use crate::state::AppState;
use crate::utils;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

struct Extracted {
    engine: String,
    pages: Vec<(i64, String)>,
}

fn merge_parsed(target: &mut ParsedReport, src: ParsedReport) {
    if target.hospital.is_none() {
        target.hospital = src.hospital;
    }
    if target.report_type.is_none() {
        target.report_type = src.report_type;
    }
    if target.exam_date.is_none() {
        target.exam_date = src.exam_date;
    }
    target.items.extend(src.items);
}

fn extract_content(
    app: &AppHandle,
    bytes: &[u8],
    file_type: &str,
    path: &Path,
) -> AppResult<Extracted> {
    if file_type == "pdf" {
        // 强制分流：sidecar 检测到文字层时，只走文字解析。
        // 即使解析出 0 项，也绝不回退 OCR；留给复核页人工处理。
        let parsed = pdf_service::parse_with_pdfplumber(app, path)?;
        if pdf_service::pdf_route(parsed.has_text_layer) == pdf_service::PdfRoute::TextOnly {
            let pages: Vec<(i64, String)> = parsed
                .pages
                .into_iter()
                .map(|p| (p.page_no, pdf_service::normalize_pdf_text(&p.text)))
                .collect();
            return Ok(Extracted {
                engine: parsed.engine,
                pages,
            });
        }

        // 仅限完全无文字层的扫描 PDF 才进入 OCR 流程。
        let images = pdf_service::extract_jpeg_streams(bytes);
        if images.is_empty() {
            return Ok(Extracted {
                engine: parsed.engine,
                pages: Vec::new(),
            });
        }
        return Ok(Extracted {
            engine: ocr_service::engine_label(),
            pages: ocr_service::recognize_pages(&images),
        });
    }
    // 图片：本地 OCR；用坐标把双栏列式输出重组成表格行后再解析
    let text = match ocr_service::recognize_image_words(bytes) {
        Ok(words) => ocr_service::words_to_rows(&words),
        Err(_) => ocr_service::recognize_image(bytes).unwrap_or_default(),
    };
    Ok(Extracted {
        engine: ocr_service::engine_label(),
        pages: if text.trim().is_empty() {
            Vec::new()
        } else {
            vec![(1, text)]
        },
    })
}

/// 组合报告名称：文件名已包含细分类型时不再重复追加，
/// 避免出现“尿常规（尿常规）”这类名字（类型已由“检查类型”字段单独承载）。
fn compose_report_name(base: &str, kind: Option<&str>) -> String {
    let base = base.trim();
    let kind = kind.map(str::trim).filter(|k| !k.is_empty());
    match kind {
        Some(kind) if !base.contains(kind) => format!("{base}（{kind}）"),
        _ => base.to_string(),
    }
}

fn import_one(
    state: &AppState,
    app: &AppHandle,
    member_id: &str,
    path_str: &str,
    report_type: &str,
) -> AppResult<ImportOutcome> {
    let path = Path::new(path_str);
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "未命名文件".to_string());

    let (bytes, file_type) = file_service::read_source(path)?;
    let source_hash = utils::sha256_hex(&bytes);

    // 1. 重复导入校验（同成员 + 相同明文哈希）
    let existing = state.with_db(|conn| {
        member_repo::get_or_err(conn, member_id)?;
        crate::database::repository::report::find_by_hash(conn, member_id, &source_hash)
    })?;
    if let Some(report_id) = existing {
        return Ok(ImportOutcome {
            job_id: String::new(),
            candidate_id: None,
            report_id: Some(report_id),
            engine: "dedupe".to_string(),
            status: "duplicate".to_string(),
            item_count: 0,
            message: "该报告已导入过（文件哈希一致），已跳过重复导入。".to_string(),
        });
    }

    // 2. 加密原始文件（磁盘不留明文）
    let file_key = state.file_key()?;
    let vault = state.vault_dir();
    let (rel_name, cipher_hash) = file_service::store_encrypted(&vault, &file_key, &bytes)?;

    // 3. 创建导入任务
    let job_id = match state.with_db(|conn| {
        cand_repo::create_job(conn, member_id, &filename, &file_type, Some(&rel_name), &source_hash)
    }) {
        Ok(id) => id,
        Err(err) => {
            let _ = file_service::remove(&vault, &rel_name);
            return Err(err);
        }
    };

    // 4. 文本提取 / OCR（PDF 分流规则已在 extract_content 内强制执行）
    let extracted = match extract_content(app, &bytes, &file_type, path) {
        Ok(v) => v,
        Err(err) => {
            state.with_db(|conn| {
                cand_repo::update_job(
                    conn,
                    &job_id,
                    &cand_repo::JobPatch {
                        status: Some("failed"),
                        progress: Some(100),
                        engine: Some(ocr_service::engine_label().as_str()),
                        error_message: Some(&err.message),
                        candidate_id: None,
                        report_id: None,
                        raw_text: None,
                    },
                )
            })?;
            let _ = file_service::remove(&vault, &rel_name);
            return Err(err);
        }
    };

    let dict_names = state.with_db(|conn| {
        let items = dictionary::items(conn, None)?;
        let mut names = Vec::new();
        for item in items {
            names.push(item.standard_name.clone());
            if let Some(a) = item.abbreviation {
                names.push(a);
            }
            for alias in item.aliases {
                names.push(alias);
            }
        }
        Ok(names)
    })?;

    let mut parsed = ParsedReport::default();
    for (page_no, text) in &extracted.pages {
        merge_parsed(
            &mut parsed,
            parser::parse_report(text, *page_no, &dict_names),
        );
    }

    let joined_text = if extracted.pages.is_empty() {
        String::new()
    } else {
        extracted
            .pages
            .iter()
            .map(|(no, text)| format!("----- 第{no}页 -----\n{text}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let report_name = compose_report_name(
        &parser::report_name_from_filename(&filename),
        parsed.report_type.as_deref(),
    );

    // 5. 写入候选数据（与正式结果表完全隔离）
    let candidate_id = state.with_db(|conn| {
        let tx = conn.unchecked_transaction()?;
        let candidate_id = cand_repo::create_candidate(
            &tx,
            &cand_repo::NewCandidate {
                member_id,
                job_id: Some(&job_id),
                report_name: &report_name,
                hospital_name: parsed.hospital.clone(),
                // 类型由用户在导入时选择；OCR 识别到的细分名称保留在报告名称中。
                report_type: Some(report_type.to_string()),
                examination_date: parsed.exam_date.clone(),
                page_count: extracted.pages.len().max(1) as i64,
                ocr_engine: &extracted.engine,
                raw_text: Some(joined_text.clone()),
            },
        )?;

        let mut batch: Vec<(CandidateItemInput, f64, String)> = Vec::new();
        for item in &parsed.items {
            batch.push((
                CandidateItemInput {
                    item_name: item.name.clone(),
                    item_code: item.code.clone(),
                    result_text: item.result_text.clone(),
                    abnormal_status: Some(item.abnormal_status.clone()),
                    unit: item.unit.clone(),
                    reference_min: item.ref_min,
                    reference_max: item.ref_max,
                    reference_text: item.ref_text.clone(),
                    page_no: Some(item.page_no),
                    remark: None,
                    dictionary_item_id: None,
                },
                item.confidence,
                item.raw.clone(),
            ));
        }
        cand_repo::add_parsed_items(&tx, &candidate_id, &batch)?;

        cand_repo::update_job(
            &tx,
            &job_id,
            &cand_repo::JobPatch {
                status: Some("needs_review"),
                progress: Some(100),
                engine: Some(&extracted.engine),
                error_message: None,
                candidate_id: Some(&candidate_id),
                report_id: None,
                raw_text: Some(&joined_text),
            },
        )?;
        tx.commit()?;
        let _ = cipher_hash;
        Ok(candidate_id)
    })?;

    let item_count = parsed.items.len() as i64;
    let message = if extracted.pages.is_empty() {
        "未能从文件中提取到文字，请在复核页手动录入检测项目。".to_string()
    } else if item_count == 0 {
        "已提取文字但未匹配到检测项目，请在复核页手动补充。".to_string()
    } else {
        format!("识别完成，共 {item_count} 个候选项目，等待人工复核。")
    };

    Ok(ImportOutcome {
        job_id,
        candidate_id: Some(candidate_id),
        report_id: None,
        engine: extracted.engine,
        status: "needs_review".to_string(),
        item_count,
        message,
    })
}

#[tauri::command]
pub async fn import_medical_report(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    member_id: String,
    file_paths: Vec<String>,
    report_type: String,
) -> AppResult<Vec<ImportOutcome>> {
    if file_paths.is_empty() {
        return Err(AppError::validation("请先选择要导入的报告文件。"));
    }
    if file_paths.len() > 50 {
        return Err(AppError::validation("单次最多导入 50 份报告。"));
    }
    let report_type = report_type.trim().to_string();
    if !utils::is_report_type(&report_type) {
        return Err(AppError::validation(utils::report_type_hint()));
    }
    let st = Arc::clone(&state);
    let app_handle = app.clone();
    // 解析与 OCR 在阻塞线程池执行，避免阻塞窗口主线程。
    tauri::async_runtime::spawn_blocking(move || {
        let mut outcomes = Vec::new();
        for path in file_paths {
            match import_one(&st, &app_handle, &member_id, &path, &report_type) {
                Ok(outcome) => outcomes.push(outcome),
                Err(err) => outcomes.push(ImportOutcome {
                    job_id: String::new(),
                    candidate_id: None,
                    report_id: None,
                    engine: "none".to_string(),
                    status: "failed".to_string(),
                    item_count: 0,
                    message: format!("{}：{}", Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.clone()), err.message),
                }),
            }
        }
        Ok(outcomes)
    })
    .await
    .map_err(|e| AppError::internal(format!("导入任务异常终止：{e}")))?
}

#[tauri::command]
pub fn get_import_jobs(
    state: State<'_, Arc<AppState>>,
    member_id: Option<String>,
) -> AppResult<Vec<crate::models::ImportJobRow>> {
    state.with_db(|conn| cand_repo::list_jobs(conn, member_id.as_deref(), 30))
}

/// 删除单条导入任务记录；未确认的候选数据与实际密文文件一并清理。
#[tauri::command]
pub fn delete_import_job(state: State<'_, Arc<AppState>>, job_id: String) -> AppResult<()> {
    let vault = state.vault_dir();
    let encrypted_path = state.with_db(|conn| {
        let tx = conn.unchecked_transaction()?;
        let path = cand_repo::delete_job(&tx, &job_id)?;
        tx.commit()?;
        Ok(path)
    })?;
    if let Some(rel) = encrypted_path {
        let _ = file_service::remove(&vault, &rel);
    }
    Ok(())
}

#[tauri::command]
pub fn get_ocr_availability() -> AppResult<bool> {
    Ok(ocr_service::is_available())
}

#[cfg(test)]
mod tests {
    use super::compose_report_name;

    #[test]
    fn report_name_never_repeats_type() {
        assert_eq!(compose_report_name("尿常规", Some("尿常规")), "尿常规");
        assert_eq!(compose_report_name("尿常规报告单", Some("尿常规")), "尿常规报告单");
        assert_eq!(compose_report_name("血常规", Some("检验报告")), "血常规（检验报告）");
        assert_eq!(compose_report_name("血常规", None), "血常规");
        assert_eq!(compose_report_name("血常规", Some("  ")), "血常规");
    }
}
