//! OCR 导入任务与候选数据仓储层。
//!
//! 候选数据（report_candidate / report_candidate_item）与正式结果（examination_result）
//! 严格分离：只有经过人工确认的候选项目才会被写入正式结果表。

use crate::errors::{AppError, AppResult};
use crate::models::{
    CandidateItem, CandidateItemInput, CandidateItemPatch, ImportJobRow, ReportCandidate,
};
use crate::utils;
use rusqlite::{params, Connection, OptionalExtension, Row};

/* ------------------------------- 导入任务 ------------------------------- */

pub fn create_job(
    conn: &Connection,
    member_id: &str,
    source_filename: &str,
    file_type: &str,
    encrypted_path: Option<&str>,
    source_hash: &str,
) -> AppResult<String> {
    let id = utils::new_id();
    let now = utils::now_ms();
    conn.execute(
        "INSERT INTO report_import_job
         (id, member_id, source_filename, file_type, status, progress, engine,
          error_message, candidate_id, report_id, encrypted_path, raw_text, source_hash, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'running', 5, 'pending', NULL, NULL, NULL, ?5, NULL, ?6, ?7, ?7)",
        params![id, member_id, source_filename, file_type, encrypted_path, source_hash, now],
    )?;
    Ok(id)
}

/// 导入任务关联的原始文件信息（复核确认时建立 report_file 记录）。
pub struct JobFileInfo {
    pub encrypted_path: String,
    pub source_filename: String,
    pub file_type: String,
    pub source_hash: Option<String>,
}

pub fn job_file_info(conn: &Connection, job_id: &str) -> AppResult<Option<JobFileInfo>> {
    Ok(conn
        .query_row(
            "SELECT COALESCE(encrypted_path, ''), source_filename, file_type, source_hash
             FROM report_import_job WHERE id = ?1",
            [job_id],
            |row| {
                Ok(JobFileInfo {
                    encrypted_path: row.get(0)?,
                    source_filename: row.get(1)?,
                    file_type: row.get(2)?,
                    source_hash: row.get(3)?,
                })
            },
        )
        .optional()?)
}

pub fn job_file_info_by_candidate(
    conn: &Connection,
    candidate_id: &str,
) -> AppResult<Option<JobFileInfo>> {
    Ok(conn
        .query_row(
            "SELECT COALESCE(encrypted_path, ''), source_filename, file_type, source_hash
             FROM report_import_job WHERE candidate_id = ?1",
            [candidate_id],
            |row| {
                Ok(JobFileInfo {
                    encrypted_path: row.get(0)?,
                    source_filename: row.get(1)?,
                    file_type: row.get(2)?,
                    source_hash: row.get(3)?,
                })
            },
        )
        .optional()?)
}

pub struct JobPatch<'a> {
    pub status: Option<&'a str>,
    pub progress: Option<i64>,
    pub engine: Option<&'a str>,
    pub error_message: Option<&'a str>,
    pub candidate_id: Option<&'a str>,
    pub report_id: Option<&'a str>,
    pub raw_text: Option<&'a str>,
}

pub fn update_job(conn: &Connection, job_id: &str, patch: &JobPatch<'_>) -> AppResult<()> {
    conn.execute(
        "UPDATE report_import_job SET
            status = COALESCE(?1, status),
            progress = COALESCE(?2, progress),
            engine = COALESCE(?3, engine),
            error_message = ?4,
            candidate_id = COALESCE(?5, candidate_id),
            report_id = COALESCE(?6, report_id),
            raw_text = COALESCE(?7, raw_text),
            updated_at = ?8
         WHERE id = ?9",
        params![
            patch.status,
            patch.progress,
            patch.engine,
            patch.error_message,
            patch.candidate_id,
            patch.report_id,
            patch.raw_text,
            utils::now_ms(),
            job_id
        ],
    )?;
    Ok(())
}

/// 删除候选数据及其全部检测项目。
pub fn delete_candidate_cascade(conn: &Connection, candidate_id: &str) -> AppResult<()> {
    conn.execute(
        "DELETE FROM report_candidate_item WHERE candidate_id = ?1",
        [candidate_id],
    )?;
    conn.execute("DELETE FROM report_candidate WHERE id = ?1", [candidate_id])?;
    Ok(())
}

/// 删除导入任务记录。
///
/// 若任务仍有关联的未确认候选数据，则一并删除候选数据与检测项目；
/// 已确认并生成正式报告的任务只删除任务记录，不影响正式报告。
/// 返回该任务关联的加密文件相对路径（供调用方清理）。
pub fn delete_job(conn: &Connection, job_id: &str) -> AppResult<Option<String>> {
    let info: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT COALESCE(encrypted_path, ''), candidate_id FROM report_import_job WHERE id = ?1",
            [job_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if info.is_none() {
        return Ok(None);
    }

    if let Some(candidate_id) = info.as_ref().and_then(|(_, c)| c.as_deref()) {
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM report_candidate WHERE id = ?1",
                [candidate_id],
                |row| row.get(0),
            )
            .optional()?;
        if status.as_deref() != Some("confirmed") {
            delete_candidate_cascade(conn, candidate_id)?;
        }
    }

    conn.execute("DELETE FROM report_import_job WHERE id = ?1", [job_id])?;
    Ok(info
        .map(|(path, _)| path)
        .filter(|path| !path.is_empty()))
}

pub fn list_jobs(conn: &Connection, member_id: Option<&str>, limit: i64) -> AppResult<Vec<ImportJobRow>> {
    let sql = "SELECT j.id, j.member_id, m.name, j.source_filename, j.file_type, j.status,
                      j.progress, j.engine, j.error_message, j.candidate_id, j.report_id,
                      j.created_at, j.updated_at
               FROM report_import_job j
               JOIN family_member m ON m.id = j.member_id
               WHERE (?1 IS NULL OR j.member_id = ?1)
               ORDER BY j.created_at DESC LIMIT ?2";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![member_id, limit], |row| {
        Ok(ImportJobRow {
            id: row.get(0)?,
            member_id: row.get(1)?,
            member_name: row.get(2)?,
            source_filename: row.get(3)?,
            file_type: row.get(4)?,
            status: row.get(5)?,
            progress: row.get(6)?,
            engine: row.get(7)?,
            error_message: row.get(8)?,
            candidate_id: row.get(9)?,
            report_id: row.get(10)?,
            created_at: row.get(11)?,
            updated_at: row.get(12)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/* ------------------------------- 候选报告 ------------------------------- */

pub struct NewCandidate<'a> {
    pub member_id: &'a str,
    pub job_id: Option<&'a str>,
    pub report_name: &'a str,
    pub hospital_name: Option<String>,
    pub report_type: Option<String>,
    pub examination_date: Option<String>,
    pub page_count: i64,
    pub ocr_engine: &'a str,
    pub raw_text: Option<String>,
}

pub fn create_candidate(conn: &Connection, new: &NewCandidate<'_>) -> AppResult<String> {
    let id = utils::new_id();
    let now = utils::now_ms();
    conn.execute(
        "INSERT INTO report_candidate
         (id, member_id, job_id, report_name, hospital_name, report_type, examination_date,
          page_count, ocr_engine, status, raw_text, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'reviewing', ?10, ?11, ?11)",
        params![
            id,
            new.member_id,
            new.job_id,
            new.report_name,
            new.hospital_name,
            utils::normalize_report_type(new.report_type.as_deref()),
            new.examination_date,
            new.page_count,
            new.ocr_engine,
            new.raw_text,
            now
        ],
    )?;
    Ok(id)
}

/// 写入一条候选项目。
///
/// `forced_standard_id` 用于复核页手动补充：用户已从字典选定项目，跳过名称匹配；
/// 导入解析链路传 None，由 match_item 自动匹配。
pub fn add_item(
    conn: &Connection,
    candidate_id: &str,
    item: &CandidateItemInput,
    seq: i64,
    confidence: f64,
    forced_standard_id: Option<&str>,
) -> AppResult<String> {
    let id = utils::new_id();
    let now = utils::now_ms();
    let value = parse_number(&item.result_text);
    let standard_id = match forced_standard_id {
        Some(forced) => {
            // 校验字典项目确实存在，避免写入悬空引用。
            super::dictionary::item_name(conn, forced)?
                .ok_or_else(|| AppError::not_found("所选字典项目不存在或已被删除，请重新选择。"))?;
            Some(forced.to_string())
        }
        None => {
            // 检查类型已收敛为三类；细分项目名称保存在 report_name 中，仍需据此选择字典分类。
            let header = conn
                .query_row(
                    "SELECT report_name, report_type FROM report_candidate WHERE id = ?1",
                    [candidate_id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                        ))
                    },
                )
                .optional()?;
            let hint = match header {
                Some((name, kind)) => super::dictionary::category_hint_for_text(
                    conn,
                    &format!("{name} {}", kind.unwrap_or_default()),
                )?,
                None => None,
            };
            super::dictionary::match_item(
                conn,
                &item.item_name,
                item.item_code.as_deref(),
                hint.as_deref(),
            )?
        }
    };

    // 复核补充项目时，字典定义作为单位与参考范围的权威来源：
    // 前端未录入的字段自动回显字典默认值，避免重复手动录入。
    let (unit, reference_min, reference_max, reference_text) = match &standard_id {
        Some(sid) => {
            let defaults: Option<(
                Option<String>,
                Option<String>,
                Option<f64>,
                Option<f64>,
            )> = conn
                .query_row(
                    "SELECT default_unit, default_reference_text,
                            default_reference_min, default_reference_max
                     FROM examination_item WHERE id = ?1",
                    [sid],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?;
            match defaults {
                Some((def_unit, def_text, def_min, def_max)) => (
                    item.unit.clone().filter(|v| !v.trim().is_empty()).or(def_unit),
                    item.reference_min.or(def_min),
                    item.reference_max.or(def_max),
                    item.reference_text.clone().filter(|v| !v.trim().is_empty()).or(def_text),
                ),
                None => (
                    item.unit.clone(),
                    item.reference_min,
                    item.reference_max,
                    item.reference_text.clone(),
                ),
            }
        }
        None => (
            item.unit.clone(),
            item.reference_min,
            item.reference_max,
            item.reference_text.clone(),
        ),
    };
    let status = item.abnormal_status.clone().unwrap_or_else(|| {
        utils::classify_abnormal(value, reference_min, reference_max, &item.result_text)
    });

    conn.execute(
        "INSERT INTO report_candidate_item
         (id, candidate_id, seq, page_no, raw_text, item_name, item_code, standard_item_id,
          result_text, result_value, unit, reference_min, reference_max, reference_text,
          abnormal_status, confidence, edited, confirmed, remark, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 0, 0, ?16, ?17, ?17)",
        params![
            id,
            candidate_id,
            seq,
            item.page_no.unwrap_or(1),
            item.item_name.trim(),
            item.item_code,
            standard_id,
            item.result_text.trim(),
            value,
            unit,
            reference_min,
            reference_max,
            reference_text,
            status,
            confidence,
            item.remark,
            now
        ],
    )?;
    Ok(id)
}

/// 批量写入解析结果（同一次解析，置信度相同）。
pub fn add_parsed_items(
    conn: &Connection,
    candidate_id: &str,
    items: &[(CandidateItemInput, f64, String)],
) -> AppResult<i64> {
    let mut seq = 0i64;
    for (item, confidence, raw) in items {
        seq += 1;
        let id = add_item(conn, candidate_id, item, seq, *confidence, None)?;
        conn.execute(
            "UPDATE report_candidate_item SET raw_text = ?1 WHERE id = ?2",
            params![raw, id],
        )?;
    }
    Ok(seq)
}

fn map_candidate(row: &Row<'_>) -> rusqlite::Result<ReportCandidate> {
    let raw: Option<String> = row.get(12)?;
    let excerpt: String = raw
        .as_deref()
        .map(|t| {
            let cleaned = t.replace(['\r', '\n'], " ");
            let trimmed = cleaned.trim();
            let take: String = trimmed.chars().take(120).collect();
            take
        })
        .unwrap_or_default();
    Ok(ReportCandidate {
        id: row.get(0)?,
        member_id: row.get(1)?,
        member_name: row.get(2)?,
        job_id: row.get(3)?,
        report_name: row.get(4)?,
        hospital_name: row.get(5)?,
        report_type: row.get(6)?,
        examination_date: row.get(7)?,
        page_count: row.get(8)?,
        ocr_engine: row.get(9)?,
        status: row.get(10)?,
        raw_text_excerpt: excerpt,
        created_at: row.get(11)?,
        updated_at: row.get(13)?,
        items: Vec::new(),
    })
}

const CANDIDATE_SELECT: &str = "
SELECT c.id, c.member_id, m.name, c.job_id, c.report_name, c.hospital_name, c.report_type,
       c.examination_date, c.page_count, c.ocr_engine, c.status, c.created_at, c.raw_text, c.updated_at
FROM report_candidate c
JOIN family_member m ON m.id = c.member_id";

fn map_item(row: &Row<'_>) -> rusqlite::Result<CandidateItem> {    Ok(CandidateItem {
        id: row.get(0)?,
        candidate_id: row.get(1)?,
        seq: row.get(2)?,
        page_no: row.get(3)?,
        raw_text: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
        item_name: row.get(5)?,
        item_code: row.get(6)?,
        standard_item_id: row.get(7)?,
        result_text: row.get(8)?,
        result_value: row.get(9)?,
        unit: row.get(10)?,
        reference_min: row.get(11)?,
        reference_max: row.get(12)?,
        reference_text: row.get(13)?,
        abnormal_status: row.get(14)?,
        confidence: row.get(15)?,
        edited: row.get::<_, i64>(16)? != 0,
        confirmed: row.get::<_, i64>(17)? != 0,
        remark: row.get(18)?,
    })
}

pub fn get_candidate(conn: &Connection, candidate_id: &str) -> AppResult<ReportCandidate> {    let sql = format!("{CANDIDATE_SELECT} WHERE c.id = ?1");
    let mut stmt = conn.prepare(&sql)?;
    let mut candidate = stmt
        .query_row([candidate_id], map_candidate)
        .optional()?
        .ok_or_else(|| AppError::not_found("候选识别数据不存在或已被丢弃。"))?;
    drop(stmt);

    let mut stmt = conn.prepare(
        "SELECT id, candidate_id, seq, page_no, raw_text, item_name, item_code, standard_item_id,
                result_text, result_value, unit, reference_min, reference_max, reference_text,
                abnormal_status, confidence, edited, confirmed, remark
         FROM report_candidate_item WHERE candidate_id = ?1 ORDER BY seq ASC",
    )?;
    let rows = stmt.query_map([candidate_id], map_item)?;
    for r in rows {
        candidate.items.push(r?);
    }
    Ok(candidate)
}

/// 读取单个候选项目（用于编辑后回读服务端重算的异常状态）。
pub fn get_item(conn: &Connection, item_id: &str) -> AppResult<CandidateItem> {
    let mut stmt = conn.prepare(
        "SELECT id, candidate_id, seq, page_no, raw_text, item_name, item_code, standard_item_id,
                result_text, result_value, unit, reference_min, reference_max, reference_text,
                abnormal_status, confidence, edited, confirmed, remark
         FROM report_candidate_item WHERE id = ?1",
    )?;
    Ok(stmt
        .query_row([item_id], map_item)
        .optional()?
        .ok_or_else(|| AppError::not_found("候选项目不存在。"))?)
}

pub fn list_candidates(conn: &Connection, member_id: Option<&str>, status: Option<&str>) -> AppResult<Vec<ReportCandidate>> {
    let sql = format!(
        "{CANDIDATE_SELECT}
         WHERE (?1 IS NULL OR c.member_id = ?1) AND (?2 IS NULL OR c.status = ?2)
         ORDER BY c.created_at DESC LIMIT 100"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![member_id, status], map_candidate)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn update_header(
    conn: &Connection,
    candidate_id: &str,
    name: Option<&str>,
    hospital: Option<&str>,
    report_type: Option<&str>,
    exam_date: Option<&str>,
) -> AppResult<()> {
    let normalized_type = report_type.map(|v| utils::normalize_report_type(Some(v)));
    conn.execute(
        "UPDATE report_candidate SET
            report_name = COALESCE(?1, report_name),
            hospital_name = COALESCE(?2, hospital_name),
            report_type = COALESCE(?3, report_type),
            examination_date = COALESCE(?4, examination_date),
            updated_at = ?5
         WHERE id = ?6",
        params![name, hospital, normalized_type, exam_date, utils::now_ms(), candidate_id],
    )?;
    Ok(())
}

pub fn update_item(conn: &Connection, item_id: &str, patch: &CandidateItemPatch) -> AppResult<()> {
    let current: (String, Option<f64>, Option<f64>) = conn
        .query_row(
            "SELECT result_text, reference_min, reference_max FROM report_candidate_item WHERE id = ?1",
            [item_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("候选项目不存在。"))?;

    let result_text = patch.result_text.clone().unwrap_or_else(|| current.0.clone());
    let ref_min = patch.reference_min.or(current.1);
    let ref_max = patch.reference_max.or(current.2);
    let value = parse_number(&result_text);
    let status = utils::classify_abnormal(value, ref_min, ref_max, &result_text);

    // 取所属候选报告的报告名与类型，用于在同代号跨类型场景下正确归属标准项目。
    let header: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT c.report_name, c.report_type FROM report_candidate c
             JOIN report_candidate_item i ON i.candidate_id = c.id
             WHERE i.id = ?1",
            [item_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                ))
            },
        )
        .optional()?;
    let hint = match header {
        Some((name, kind)) => super::dictionary::category_hint_for_text(
            conn,
            &format!("{name} {}", kind.unwrap_or_default()),
        )?,
        None => None,
    };

    let standard_id = match (&patch.item_name, &patch.item_code) {
        (Some(name), code) => {
            super::dictionary::match_item(conn, name, code.as_deref(), hint.as_deref())?
        }
        (None, Some(code)) => {
            let name: String = conn.query_row(
                "SELECT item_name FROM report_candidate_item WHERE id = ?1",
                [item_id],
                |row| row.get(0),
            )?;
            super::dictionary::match_item(conn, &name, Some(code), hint.as_deref())?
        }
        (None, None) => None,
    };

    conn.execute(
        "UPDATE report_candidate_item SET
            item_name = COALESCE(?1, item_name),
            item_code = COALESCE(?2, item_code),
            standard_item_id = COALESCE(?3, standard_item_id),
            result_text = ?4,
            result_value = ?5,
            unit = COALESCE(?6, unit),
            reference_min = ?7,
            reference_max = ?8,
            reference_text = COALESCE(?9, reference_text),
            page_no = COALESCE(?10, page_no),
            remark = COALESCE(?11, remark),
            abnormal_status = ?12,
            confirmed = COALESCE(?13, confirmed),
            edited = 1,
            updated_at = ?14
         WHERE id = ?15",
        params![
            patch.item_name,
            patch.item_code,
            standard_id,
            result_text,
            value,
            patch.unit,
            ref_min,
            ref_max,
            patch.reference_text,
            patch.page_no,
            patch.remark,
            status,
            patch.confirmed.map(|c| if c { 1 } else { 0 }),
            utils::now_ms(),
            item_id
        ],
    )?;
    Ok(())
}

pub fn delete_item(conn: &Connection, item_id: &str) -> AppResult<()> {
    let affected = conn.execute("DELETE FROM report_candidate_item WHERE id = ?1", [item_id])?;
    if affected == 0 {
        return Err(AppError::not_found("候选项目不存在。"));
    }
    Ok(())
}

/// 仅更新“确认”勾选状态，不改写 `edited` 标记。
///
/// 勾选确认不代表人工改动了项目内容；若顺带置 `edited = 1`，会让字典补充后的
/// 自动重匹配（仅处理 `edited = 0`）永远跳过该行。人工编辑内容请走 `update_item`。
pub fn set_confirmed(conn: &Connection, item_id: &str, confirmed: bool) -> AppResult<()> {
    let affected = conn.execute(
        "UPDATE report_candidate_item SET confirmed = ?1, updated_at = ?2 WHERE id = ?3",
        params![if confirmed { 1 } else { 0 }, utils::now_ms(), item_id],
    )?;
    if affected == 0 {
        return Err(AppError::not_found("候选项目不存在。"));
    }
    Ok(())
}

pub fn confirm_all_items(conn: &Connection, candidate_id: &str) -> AppResult<i64> {
    let affected = conn.execute(
        "UPDATE report_candidate_item SET confirmed = 1, updated_at = ?1
         WHERE candidate_id = ?2 AND confirmed = 0",
        params![utils::now_ms(), candidate_id],
    )?;
    Ok(affected as i64)
}

pub fn discard(conn: &Connection, candidate_id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE report_candidate SET status = 'discarded', updated_at = ?1 WHERE id = ?2",
        params![utils::now_ms(), candidate_id],
    )?;
    Ok(())
}

pub fn count_items(conn: &Connection, candidate_id: &str) -> AppResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM report_candidate_item WHERE candidate_id = ?1",
        [candidate_id],
        |row| row.get(0),
    )?)
}

/// 字典补充后重新匹配候选项目。
///
/// 只补「未匹配且未经人工编辑」的行：`standard_item_id IS NULL AND edited = 0`。
/// 人工订正过的行保持原样，避免悄悄改写用户操作；已匹配的行也不会被换绑。
pub fn rematch_unmatched_items(conn: &Connection, candidate_id: &str) -> AppResult<i64> {
    let header: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT report_name, report_type FROM report_candidate WHERE id = ?1",
            [candidate_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?;
    let (report_name, report_type) =
        header.ok_or_else(|| AppError::not_found("候选报告不存在或已被丢弃。"))?;
    let hint = super::dictionary::category_hint_for_text(
        conn,
        &format!("{} {}", report_name, report_type.unwrap_or_default()),
    )?;

    let rows: Vec<(String, String, Option<String>)> = {
        let mut stmt = conn.prepare(
            "SELECT id, item_name, item_code FROM report_candidate_item
             WHERE candidate_id = ?1 AND standard_item_id IS NULL AND edited = 0",
        )?;
        let mapped = stmt.query_map([candidate_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        let mut collected = Vec::new();
        for row in mapped {
            collected.push(row?);
        }
        collected
    };

    let mut updated = 0i64;
    for (id, item_name, item_code) in rows {
        if let Some(standard_id) = super::dictionary::match_item(
            conn,
            &item_name,
            item_code.as_deref(),
            hint.as_deref(),
        )? {
            conn.execute(
                "UPDATE report_candidate_item SET standard_item_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![standard_id, utils::now_ms(), id],
            )?;
            updated += 1;
        }
    }
    Ok(updated)
}

/// 从候选行已绑定的字典项目推导报告所属分类（多数票）。
/// 与 v9 历史回填口径一致：同一报告下出现多个分类时取出现次数最多的分类。
pub fn infer_category_id(conn: &Connection, candidate_id: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT i.category_id
             FROM report_candidate_item ci
             JOIN examination_item i ON i.id = ci.standard_item_id
             WHERE ci.candidate_id = ?1 AND i.category_id IS NOT NULL
             GROUP BY i.category_id
             ORDER BY COUNT(*) DESC, i.category_id ASC
             LIMIT 1",
            [candidate_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
}

/// 将候选项目写入正式结果表（仅 confirmed = 1 的项目）。
pub fn flush_confirmed_items(
    conn: &Connection,
    candidate_id: &str,
    member_id: &str,
    report_id: &str,
    test_date: Option<&str>,
) -> AppResult<(i64, i64)> {
    let mut stmt = conn.prepare(
        "SELECT id, item_name, item_code, standard_item_id, result_text, result_value, unit,
                reference_min, reference_max, reference_text, abnormal_status
         FROM report_candidate_item WHERE candidate_id = ?1 AND confirmed = 1 ORDER BY seq ASC",
    )?;
    let rows = stmt.query_map([candidate_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, Option<f64>>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, Option<f64>>(7)?,
            row.get::<_, Option<f64>>(8)?,
            row.get::<_, Option<String>>(9)?,
            row.get::<_, String>(10)?,
        ))
    })?;
    let collected: Vec<_> = {
        let mut v = Vec::new();
        for r in rows {
            v.push(r?);
        }
        v
    };
    drop(stmt);

    let mut count = 0i64;
    let mut abnormal = 0i64;
    let now = utils::now_ms();
    for (_id, item_name, item_code, standard_id, result_text, value, unit, rmin, rmax, rtext, status) in collected {
        let original_name = match &item_code {
            Some(code) if !code.trim().is_empty() => format!("{item_name} {code}"),
            _ => item_name.clone(),
        };
        conn.execute(
            "INSERT INTO examination_result
             (id, member_id, report_id, item_id, original_item_name, result_value, result_text,
              unit, reference_min, reference_max, reference_text, abnormal_status,
              detection_method, test_date, review_status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL, ?13, 'confirmed', ?14, ?14)",
            params![
                utils::new_id(),
                member_id,
                report_id,
                standard_id,
                original_name,
                value,
                result_text,
                unit,
                rmin,
                rmax,
                rtext,
                status,
                test_date,
                now
            ],
        )?;
        count += 1;
        if matches!(status.as_str(), "high" | "low" | "abnormal") {
            abnormal += 1;
        }
    }
    Ok((count, abnormal))
}

/// 从文本中解析数值（支持 "<0.5"、"1.2×10^9" 等常见写法）。
pub fn parse_number(text: &str) -> Option<f64> {
    let cleaned = text.trim();
    if cleaned.is_empty() {
        return None;
    }
    if let Ok(v) = cleaned.parse::<f64>() {
        return Some(v);
    }
    let mut buf = String::new();
    let mut started = false;
    for ch in cleaned.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            buf.push(ch);
            started = true;
        } else if ch == '-' && !started {
            buf.push(ch);
        } else if started {
            break;
        }
    }
    if buf.is_empty() || buf == "-" {
        return None;
    }
    buf.parse::<f64>().ok()
}

/* --------------------------------- 单元测试 --------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::migrations;
    use crate::models::ExamItemInput;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        migrations::migrate(&conn).unwrap();
        conn.execute(
            "INSERT INTO family_member (id, name, gender, created_at, updated_at)
             VALUES ('m1', '测试', 'unknown', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO report_candidate
             (id, member_id, report_name, report_type, ocr_engine, status, created_at, updated_at)
             VALUES ('c1', 'm1', '血常规（检验报告）', '检验报告', 'pdfplumber', 'reviewing', 1, 1)",
            [],
        )
        .unwrap();
        conn
    }

    fn add_row(conn: &Connection, id: &str, name: &str, code: Option<&str>, standard: Option<&str>, edited: i64) {
        conn.execute(
            "INSERT INTO report_candidate_item
             (id, candidate_id, seq, item_name, item_code, standard_item_id, result_text,
              abnormal_status, confidence, edited, confirmed, created_at, updated_at)
             VALUES (?1, 'c1', 1, ?2, ?3, ?4, '1.0', 'normal', 0.5, ?5, 0, 1, 1)",
            params![id, name, code, standard, edited],
        )
        .unwrap();
    }

    #[test]
    fn rematch_fills_only_unmatched_unedited_items() {
        let conn = setup();
        add_row(&conn, "i1", "超敏C反应蛋白", Some("hs-CRP"), None, 0);
        add_row(&conn, "i2", "手工订正项", None, None, 1);
        add_row(&conn, "i3", "白细胞", Some("WBC"), Some("item_WBC"), 0);

        // 字典里还没有该项目：不应补任何行。
        assert_eq!(rematch_unmatched_items(&conn, "c1").unwrap(), 0);

        // 新增字典项目后：只补 i1；人工订正的 i2 与已匹配的 i3 保持不变。
        crate::database::repository::dictionary::create_item(
            &conn,
            &ExamItemInput {
                category_id: "cat_cbc".to_string(),
                standard_name: "超敏C反应蛋白".to_string(),
                english_name: None,
                abbreviation: Some("hs-CRP".to_string()),
                aliases: vec![],
                default_unit: Some("mg/L".to_string()),
                default_reference_text: None,
                default_reference_min: None,
                default_reference_max: None,
                result_type: None,
                description: None,
                sort_order: None,
            },
        )
        .unwrap();

        assert_eq!(rematch_unmatched_items(&conn, "c1").unwrap(), 1);

        let i1: Option<String> = conn
            .query_row(
                "SELECT standard_item_id FROM report_candidate_item WHERE id = 'i1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(i1.is_some(), "新增字典项后应自动匹配");
        let i2: Option<String> = conn
            .query_row(
                "SELECT standard_item_id FROM report_candidate_item WHERE id = 'i2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(i2, None, "人工订正过的行不得被重匹配");
        let i1_edited: i64 = conn
            .query_row("SELECT edited FROM report_candidate_item WHERE id = 'i1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(i1_edited, 0, "自动匹配不应标记为人工编辑");
    }
}
