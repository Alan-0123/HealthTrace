//! 报告管理命令。

use crate::database::repository::report as repo;
use crate::errors::{AppError, AppResult};
use crate::models::{
    ExamDetailExportQuery, ExamExportColumn, ExamExportPayload, MedicalReport, PageResult,
    ReportDetail, ReportFilePayload, ReportFilterOptions, ReportQuery, ReportUpdateInput,
};
use crate::services::{export_service, file_service};
use crate::state::AppState;
use crate::utils;
use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn get_report_list(
    state: State<'_, Arc<AppState>>,
    query: ReportQuery,
) -> AppResult<PageResult<MedicalReport>> {
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(20).clamp(1, 200);
    state.with_db(|conn| {
        let (items, total) = repo::list(conn, &query)?;
        Ok(PageResult {
            items,
            total,
            page,
            page_size,
        })
    })
}

#[tauri::command]
pub fn get_report_detail(
    state: State<'_, Arc<AppState>>,
    report_id: String,
) -> AppResult<ReportDetail> {
    state.with_db(|conn| repo::detail(conn, &report_id))
}

#[tauri::command]
pub fn update_report(
    state: State<'_, Arc<AppState>>,
    report_id: String,
    data: ReportUpdateInput,
) -> AppResult<MedicalReport> {
    state.with_db(|conn| {
        repo::update(conn, &report_id, &data)?;
        repo::get(conn, &report_id)?.ok_or_else(|| crate::errors::AppError::not_found("报告不存在。"))
    })
}

/// 设置报告的所属子分类；categoryId 为 null 表示清空。
#[tauri::command]
pub fn set_report_category(
    state: State<'_, Arc<AppState>>,
    report_id: String,
    category_id: Option<String>,
) -> AppResult<MedicalReport> {
    state.with_db(|conn| {
        repo::set_category(conn, &report_id, category_id.as_deref())?;
        repo::get(conn, &report_id)?.ok_or_else(|| AppError::not_found("报告不存在。"))
    })
}

#[tauri::command]
pub fn delete_report(state: State<'_, Arc<AppState>>, report_id: String) -> AppResult<()> {
    let vault = state.vault_dir();
    let paths = state.with_db(|conn| repo::delete(conn, &report_id))?;
    for rel in paths {
        let _ = file_service::remove(&vault, &rel);
    }
    Ok(())
}

fn validate_export_query(query: &ExamDetailExportQuery) -> AppResult<()> {
    let date_from = query.date_from.as_deref().filter(|v| !v.trim().is_empty());
    let date_to = query.date_to.as_deref().filter(|v| !v.trim().is_empty());
    if let Some(d) = date_from {
        if !utils::is_valid_date(d) {
            return Err(AppError::validation("开始日期格式应为 YYYY-MM-DD。"));
        }
    }
    if let Some(d) = date_to {
        if !utils::is_valid_date(d) {
            return Err(AppError::validation("结束日期格式应为 YYYY-MM-DD。"));
        }
    }
    if let (Some(from), Some(to)) = (date_from, date_to) {
        if from > to {
            return Err(AppError::validation("开始日期不能晚于结束日期。"));
        }
    }
    if let Some(kind) = query.report_type.as_deref().filter(|v| !v.trim().is_empty()) {
        if !utils::is_report_type(kind) {
            return Err(AppError::validation(utils::report_type_hint()));
        }
    }
    match query.content.as_deref().unwrap_or("details") {
        "details" | "items" => Ok(()),
        _ => Err(AppError::validation("导出内容只能选择：明细数据、做过的项目列表。")),
    }
}

fn gender_label(value: &str) -> &'static str {
    match value {
        "male" => "男",
        "female" => "女",
        _ => "未知",
    }
}

fn abnormal_label(value: &str) -> &'static str {
    match value {
        "high" => "偏高",
        "low" => "偏低",
        "abnormal" => "异常",
        "normal" => "正常",
        _ => "未判定",
    }
}

fn unknown(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        "未知"
    } else {
        trimmed
    }
}

/// 从报告备注的【原片定位】块中提取检查号/影像号；缺项按用户约定写“未知”。
fn exam_no_from_remark(remark: &str) -> String {
    for key in ["检查号/影像号", "检查号", "影像号"] {
        for sep in ["：", ":"] {
            let marker = format!("{key}{sep}");
            if let Some(pos) = remark.find(&marker) {
                let rest = &remark[pos + marker.len()..];
                let value = rest
                    .split(['\n', '\r'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if !value.is_empty() {
                    return value.to_string();
                }
            }
        }
    }
    "未知".to_string()
}

fn col(key: &str, label: &str) -> ExamExportColumn {
    ExamExportColumn {
        key: key.to_string(),
        label: label.to_string(),
        width: None,
    }
}

/// 固定列宽列：列边界不随内容变化，缺数据时也不会错位。
fn colw(key: &str, label: &str, width: u32) -> ExamExportColumn {
    ExamExportColumn {
        key: key.to_string(),
        label: label.to_string(),
        width: Some(width),
    }
}

/// 报告名称去掉尾部的检查类型后缀（`尿常规（检验报告）` → `尿常规`），
/// 因为“检查类型”已单独成字段；去掉后为空则保留原值。
/// 当前五类后缀从 REPORT_TYPES 动态生成；历史口径后缀（v3 三类与 v5 四类，
/// 报告名未随迁移改名）硬编码兼容，确保历史数据导出时同样去冗余。
fn display_report_name(name: &str) -> String {
    let trimmed = name.trim();
    let mut suffixes: Vec<String> = Vec::new();
    for t in utils::REPORT_TYPES {
        suffixes.push(format!("（{t}）"));
        suffixes.push(format!("({t})"));
    }
    // 历史报告名口径：v3 三类与 v5 四类，仅用于剥离冗余后缀。
    for t in [
        "检验",
        "影像",
        "病理",
        "数值类报告",
        "图文描述类报告",
        "波形图类报告",
        "病理图文报告",
    ] {
        suffixes.push(format!("（{t}）"));
        suffixes.push(format!("({t})"));
    }
    for suffix in &suffixes {
        if let Some(head) = trimmed.strip_suffix(suffix.as_str()) {
            let head = head.trim();
            if !head.is_empty() {
                return head.to_string();
            }
        }
    }
    trimmed.to_string()
}

/// 报告日期截到分钟（`2024-11-30 09:16:00` → `2024-11-30 09:16`），列宽更稳定。
fn format_report_date(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "未知".to_string();
    }
    let mut chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > 16 && chars.get(10) == Some(&' ') && chars.get(13) == Some(&':') {
        chars.truncate(16);
    }
    chars.into_iter().collect()
}

/// 构造统一导出网格；CSV / PDF / PNG / JPG 全部使用同一份数据。
fn build_export_payload(
    conn: &Connection,
    query: &ExamDetailExportQuery,
) -> AppResult<ExamExportPayload> {
    if query.content.as_deref() == Some("items") {
        let rows = repo::export_report_rows(conn, query)?;
        return Ok(ExamExportPayload {
            content: "items".to_string(),
            // 固定列宽：缺数据写“未知”，列边界不随内容漂移，四种导出格式共用同一网格。
            columns: vec![
                colw("memberName", "检测人", 88),
                colw("reportName", "报告名称", 100),
                colw("hospitalName", "检查医院", 196),
                colw("examNo", "检查号/影像号", 132),
                colw("examinationDate", "报告日期", 134),
                colw("reportType", "检查类型", 68),
            ],
            rows: rows
                .into_iter()
                .map(|r| {
                    vec![
                        unknown(&r.member_name).to_string(),
                        display_report_name(&r.report_name),
                        unknown(&r.hospital_name).to_string(),
                        exam_no_from_remark(&r.remark),
                        format_report_date(&r.examination_date),
                        unknown(&r.report_type).to_string(),
                    ]
                })
                .collect(),
        });
    }

    let rows = repo::export_detail_rows(conn, query)?;
    Ok(ExamExportPayload {
        content: "details".to_string(),
        columns: vec![
            col("memberName", "成员"),
            col("gender", "性别"),
            col("examinationDate", "检查日期"),
            col("reportType", "检查类型"),
            col("reportName", "报告名称"),
            col("hospitalName", "检查医院"),
            col("categoryName", "项目分类"),
            col("itemName", "检查项目"),
            col("resultText", "结果"),
            col("unit", "单位"),
            col("referenceText", "参考范围"),
            col("abnormalStatus", "异常标记"),
            col("remark", "报告备注"),
        ],
        rows: rows
            .into_iter()
            .map(|r| {
                vec![
                    r.member_name,
                    gender_label(&r.gender).to_string(),
                    r.examination_date,
                    r.report_type,
                    r.report_name,
                    r.hospital_name,
                    r.category_name,
                    r.item_name,
                    r.result_text,
                    r.unit,
                    r.reference_text,
                    abnormal_label(&r.abnormal_status).to_string(),
                    r.remark,
                ]
            })
            .collect(),
    })
}

/// 供 PDF / PNG / JPG 导出使用：返回统一网格，由前端渲染成所需格式。
#[tauri::command]
pub fn get_exam_export_payload(
    state: State<'_, Arc<AppState>>,
    query: ExamDetailExportQuery,
) -> AppResult<ExamExportPayload> {
    validate_export_query(&query)?;
    state.with_db(|conn| build_export_payload(conn, &query))
}

/// CSV 导出直接在 Rust 侧写文件，返回数据行数。
#[tauri::command]
pub fn export_exam_details(
    state: State<'_, Arc<AppState>>,
    query: ExamDetailExportQuery,
    target: String,
) -> AppResult<i64> {
    validate_export_query(&query)?;
    if target.trim().is_empty() {
        return Err(AppError::validation("请先选择导出文件的保存位置。"));
    }
    let payload = state.with_db(|conn| build_export_payload(conn, &query))?;
    let count = payload.rows.len() as i64;
    export_service::write_export_csv(&payload, &PathBuf::from(target))?;
    Ok(count)
}

/// 写入前端生成的 PDF / PNG / JPG。路径来自用户保存对话框，禁止写入数据目录。
#[tauri::command]
pub fn write_export_file(
    state: State<'_, Arc<AppState>>,
    target: String,
    data_base64: String,
) -> AppResult<()> {
    if target.trim().is_empty() {
        return Err(AppError::validation("请先选择导出文件的保存位置。"));
    }
    let bytes = utils::base64_decode(&data_base64)?;
    let path = PathBuf::from(&target);
    let abs = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map_err(|e| AppError::io_err(format!("读取当前目录失败：{e}")))?
            .join(path)
    };
    if abs.starts_with(state.data_dir()) {
        return Err(AppError::path_denied(
            "导出文件不能写入数据目录，请指定其它位置。",
        ));
    }
    if let Some(parent) = abs.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::io_err(format!("创建导出目录失败：{e}")))?;
    }
    fs::write(&abs, bytes).map_err(|e| AppError::io_err(format!("写入导出文件失败：{e}")))?;
    Ok(())
}

#[tauri::command]
pub fn get_report_filter_options(
    state: State<'_, Arc<AppState>>,
    member_id: Option<String>,
) -> AppResult<ReportFilterOptions> {
    state.with_db(|conn| repo::filter_options(conn, member_id.as_deref()))
}

/// 受控解密：只在内存中返回明文，前端仅用于即时预览（不落盘、不缓存）。
#[tauri::command]
pub fn get_report_file(
    state: State<'_, Arc<AppState>>,
    report_id: String,
) -> AppResult<ReportFilePayload> {
    let vault = state.vault_dir();
    let file_key = state.file_key()?;
    let payload = state.with_db(|conn| {
        let file = repo::file_info(conn, &report_id)?
            .ok_or_else(|| crate::errors::AppError::not_found("该报告没有关联的原始文件。"))?;
        let rel: String = conn.query_row(
            "SELECT encrypted_path FROM report_file WHERE id = ?1",
            [&file.id],
            |row| row.get(0),
        )?;
        Ok((file, rel))
    })?;
    let plain = file_service::load_decrypted(&vault, &file_key, &payload.1)?;
    Ok(ReportFilePayload {
        filename: payload.0.original_filename,
        file_type: payload.0.file_type,
        size: plain.len() as i64,
        data_base64: utils::base64_encode(&plain),
    })
}

#[cfg(test)]
mod tests {
    use super::{display_report_name, exam_no_from_remark, format_report_date};
    use crate::database::migrations;
    use crate::models::{ExamDetailExportQuery, ExamExportPayload};
    use rusqlite::Connection;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        migrations::migrate(&conn).unwrap();
        conn.execute(
            "INSERT INTO family_member (id, name, gender, created_at, updated_at)
             VALUES ('m1', '费增芳', 'female', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO medical_report
             (id, member_id, report_name, hospital_name, report_type, examination_date, remark,
              import_status, review_status, created_at, updated_at)
             VALUES ('r1', 'm1', '尿常规（检验报告）', '河南省人民医院', '检验报告', '2024-11-30 09:16:00',
                     '【原片定位】\n检查医院：河南省人民医院\n检查号/影像号：2024113000123\n报告日期：2024-11-30 09:16:00',
                     'completed', 'confirmed', 1, 1)",
            [],
        )
        .unwrap();
        conn
    }

    fn query_items() -> ExamDetailExportQuery {
        ExamDetailExportQuery {
            member_id: None,
            date_from: None,
            date_to: None,
            report_type: None,
            content: Some("items".to_string()),
        }
    }

    fn item_payload(conn: &Connection) -> ExamExportPayload {
        super::build_export_payload(conn, &query_items()).unwrap()
    }

    #[test]
    fn payload_uses_six_fixed_width_columns() {
        let payload = item_payload(&setup());
        let labels: Vec<&str> = payload.columns.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["检测人", "报告名称", "检查医院", "检查号/影像号", "报告日期", "检查类型"]
        );
        let widths: Vec<Option<u32>> = payload.columns.iter().map(|c| c.width).collect();
        assert!(widths.iter().all(|w| w.is_some()), "所有列都必须固定宽度");
        assert_eq!(payload.rows.len(), 1, "一份报告一条记录");
        assert_eq!(payload.rows[0].len(), 6);
    }

    #[test]
    fn payload_fills_each_cell_independently() {
        let payload = item_payload(&setup());
        let row = &payload.rows[0];
        assert_eq!(row[0], "费增芳");
        assert_eq!(row[1], "尿常规", "名称去掉冗余的类型后缀");
        assert_eq!(row[2], "河南省人民医院");
        assert_eq!(row[3], "2024113000123");
        assert_eq!(row[4], "2024-11-30 09:16", "报告日期截到分钟");
        assert_eq!(row[5], "检验报告");
    }

    #[test]
    fn missing_values_become_unknown_in_their_own_cells() {
        let conn = setup();
        conn.execute(
            "INSERT INTO medical_report
             (id, member_id, report_name, hospital_name, report_type, examination_date, remark,
              import_status, review_status, created_at, updated_at)
             VALUES ('r2', 'm1', '血常规', NULL, '检验报告', NULL, NULL, 'completed', 'confirmed', 1, 1)",
            [],
        )
        .unwrap();
        let payload = item_payload(&conn);
        let row = payload.rows.iter().find(|r| r[1] == "血常规").unwrap();
        assert_eq!(row[2], "未知");
        assert_eq!(row[3], "未知");
        assert_eq!(row[4], "未知");
        assert_eq!(row.len(), 6, "缺数据不会让后面的列前移");
    }

    #[test]
    fn report_name_drops_redundant_type_suffix() {
        assert_eq!(display_report_name("尿常规（检验报告）"), "尿常规");
        assert_eq!(display_report_name("胸部CT(医学影像)"), "胸部CT");
        assert_eq!(display_report_name("心电图检查（功能检查）"), "心电图检查");
        assert_eq!(display_report_name("胃镜活检（病理诊断）"), "胃镜活检");
        // 历史口径后缀（v3 三类 / v5 四类）在导出时同样去除。
        assert_eq!(display_report_name("尿常规（检验）"), "尿常规");
        assert_eq!(display_report_name("胸部CT(影像)"), "胸部CT");
        assert_eq!(display_report_name("血常规（数值类报告）"), "血常规");
        assert_eq!(display_report_name("胸部CT(图文描述类报告)"), "胸部CT");
        assert_eq!(display_report_name("尿液分析"), "尿液分析");
        assert_eq!(display_report_name("（检验报告）"), "（检验报告）");
    }

    #[test]
    fn report_date_truncated_to_minute() {
        assert_eq!(format_report_date("2024-11-30 09:16:00"), "2024-11-30 09:16");
        assert_eq!(format_report_date("2024-11-30"), "2024-11-30");
        assert_eq!(format_report_date(""), "未知");
    }

    #[test]
    fn csv_has_six_aligned_columns() {
        use crate::services::export_service;
        let payload = item_payload(&setup());
        let path = std::env::temp_dir().join("healthtrace_export_test.csv");
        export_service::write_export_csv(&payload, &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines = text.lines();
        let header = lines.next().unwrap().trim_start_matches('\u{feff}');
        let row = lines.next().unwrap();
        assert_eq!(header, "检测人,报告名称,检查医院,检查号/影像号,报告日期,检查类型");
        assert_eq!(row, "费增芳,尿常规,河南省人民医院,2024113000123,2024-11-30 09:16,检验报告");
        println!("CSV_HEADER={header}\nCSV_ROW={row}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn exam_no_falls_back_to_unknown() {
        assert_eq!(exam_no_from_remark("普通备注，没有定位信息"), "未知");
        assert_eq!(exam_no_from_remark("检查号：A123"), "A123");
    }
}
