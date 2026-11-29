//! 报告仓储层：列表查询、详情、增删改、文件关联与去重校验。

use crate::errors::{AppError, AppResult};
use crate::models::{
    ExamDetailExportQuery, ExamDetailRow, ExamResultRow, MedicalReport, ReportRecordExportRow,
    ReportDetail, ReportFileInfo, ReportFilterOptions, ReportQuery, ReportResultSummary,
    ReportUpdateInput,
};
use crate::utils;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};

const REPORT_SELECT: &str = "
SELECT r.id, r.member_id, m.name, r.report_name, r.hospital_name, r.report_type,
       r.examination_date, r.report_file_id, r.import_status, r.review_status, r.remark,
       (SELECT f.file_type FROM report_file f WHERE f.report_id = r.id ORDER BY f.created_at ASC LIMIT 1),
       (SELECT COUNT(*) FROM examination_result e WHERE e.report_id = r.id),
       (SELECT COUNT(*) FROM examination_result e
          WHERE e.report_id = r.id AND e.abnormal_status IN ('high','low','abnormal')),
       r.created_at, r.updated_at, r.category_id, c.name
FROM medical_report r
JOIN family_member m ON m.id = r.member_id
LEFT JOIN examination_category c ON c.id = r.category_id";

fn map_report(row: &Row<'_>) -> rusqlite::Result<MedicalReport> {
    Ok(MedicalReport {
        id: row.get(0)?,
        member_id: row.get(1)?,
        member_name: row.get(2)?,
        report_name: row.get(3)?,
        hospital_name: row.get(4)?,
        report_type: row.get(5)?,
        examination_date: row.get(6)?,
        report_file_id: row.get(7)?,
        import_status: row.get(8)?,
        review_status: row.get(9)?,
        remark: row.get(10)?,
        file_type: row.get(11)?,
        item_count: row.get(12)?,
        abnormal_count: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
        category_id: row.get(16)?,
        category_name: row.get(17)?,
    })
}

fn build_filters(query: &ReportQuery) -> (String, Vec<Value>) {
    let mut sql = String::from(" WHERE 1 = 1");
    let mut args: Vec<Value> = Vec::new();

    if let Some(member) = utils::clean_opt(query.member_id.clone()) {
        sql.push_str(" AND r.member_id = ?");
        args.push(Value::Text(member));
    }
    if let Some(keyword) = utils::clean_opt(query.keyword.clone()) {
        sql.push_str(" AND (r.report_name LIKE ? OR r.hospital_name LIKE ? OR m.name LIKE ? OR r.remark LIKE ?)");
        let like = format!("%{keyword}%");
        for _ in 0..4 {
            args.push(Value::Text(like.clone()));
        }
    }
    if let Some(hospital) = utils::clean_opt(query.hospital_name.clone()) {
        sql.push_str(" AND r.hospital_name = ?");
        args.push(Value::Text(hospital));
    }
    if let Some(kind) = utils::clean_opt(query.report_type.clone()) {
        sql.push_str(" AND r.report_type = ?");
        args.push(Value::Text(kind));
    }
    if let Some(from) = utils::clean_opt(query.date_from.clone()) {
        sql.push_str(" AND date(r.examination_date) >= ?");
        args.push(Value::Text(from));
    }
    if let Some(to) = utils::clean_opt(query.date_to.clone()) {
        sql.push_str(" AND date(r.examination_date) <= ?");
        args.push(Value::Text(to));
    }
    if let Some(status) = utils::clean_opt(query.import_status.clone()) {
        sql.push_str(" AND r.import_status = ?");
        args.push(Value::Text(status));
    }
    // 三态筛选：None=全部，Some(true)=仅含异常，Some(false)=仅不含异常。
    match query.abnormal_only {
        Some(true) => sql.push_str(
            " AND EXISTS (SELECT 1 FROM examination_result e
                          WHERE e.report_id = r.id
                            AND e.abnormal_status IN ('high','low','abnormal'))",
        ),
        Some(false) => sql.push_str(
            " AND NOT EXISTS (SELECT 1 FROM examination_result e
                          WHERE e.report_id = r.id
                            AND e.abnormal_status IN ('high','low','abnormal'))",
        ),
        None => {}
    }
    (sql, args)
}

pub fn list(conn: &Connection, query: &ReportQuery) -> AppResult<(Vec<MedicalReport>, i64)> {
    let (where_sql, mut args) = build_filters(query);
    let total: i64 = conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM medical_report r JOIN family_member m ON m.id = r.member_id{where_sql}"
        ),
        params_from_iter(args.iter()),
        |row| row.get(0),
    )?;

    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(20).clamp(1, 200);
    let offset = (page - 1) * page_size;

    let sql = format!(
        "{REPORT_SELECT}{where_sql}
         ORDER BY COALESCE(r.examination_date, '') DESC, r.created_at DESC
         LIMIT ? OFFSET ?"
    );
    args.push(Value::Integer(page_size));
    args.push(Value::Integer(offset));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), map_report)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok((out, total))
}

pub fn get(conn: &Connection, report_id: &str) -> AppResult<Option<MedicalReport>> {
    let sql = format!("{REPORT_SELECT} WHERE r.id = ?1");
    let mut stmt = conn.prepare(&sql)?;
    Ok(stmt.query_row([report_id], map_report).optional()?)
}

pub fn filter_options(conn: &Connection, member_id: Option<&str>) -> AppResult<ReportFilterOptions> {
    let (clause, args): (&str, Vec<Value>) = match member_id {
        Some(id) => ("WHERE member_id = ?", vec![Value::Text(id.to_string())]),
        None => ("", vec![]),
    };
    let mut hospitals = Vec::new();
    let sql = format!(
        "SELECT DISTINCT hospital_name FROM medical_report {clause}
         {} AND hospital_name IS NOT NULL AND TRIM(hospital_name) <> '' ORDER BY hospital_name",
        if clause.is_empty() { "WHERE" } else { "AND" }
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| row.get::<_, String>(0))?;
    for r in rows {
        hospitals.push(r?);
    }

    // 检查类型固定为三类下拉选项，不随成员/数据变化，保证筛选、展示与导出口径一致。
    let types = utils::REPORT_TYPES.iter().map(|t| t.to_string()).collect();

    Ok(ReportFilterOptions {
        hospitals,
        report_types: types,
    })
}

pub fn results(conn: &Connection, report_id: &str) -> AppResult<Vec<ExamResultRow>> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.member_id, e.report_id, e.item_id,
                COALESCE(i.standard_name, e.original_item_name), i.abbreviation, c.name,
                e.original_item_name, e.result_value, e.result_text, e.unit,
                e.reference_min, e.reference_max, e.reference_text, e.abnormal_status,
                e.detection_method, e.test_date, e.review_status
         FROM examination_result e
         LEFT JOIN examination_item i ON i.id = e.item_id
         LEFT JOIN examination_category c ON c.id = i.category_id
         LEFT JOIN examination_category p ON p.id = c.parent_id
         WHERE e.report_id = ?1
         ORDER BY COALESCE(p.sort_order, c.sort_order, 999), c.sort_order,
                  i.sort_order, i.standard_name, e.original_item_name",
    )?;
    let rows = stmt.query_map([report_id], |row| {
        Ok(ExamResultRow {
            id: row.get(0)?,
            member_id: row.get(1)?,
            report_id: row.get(2)?,
            item_id: row.get(3)?,
            item_name: row.get(4)?,
            abbreviation: row.get(5)?,
            category_name: row.get(6)?,
            original_item_name: row.get(7)?,
            result_value: row.get(8)?,
            result_text: row.get(9)?,
            unit: row.get(10)?,
            reference_min: row.get(11)?,
            reference_max: row.get(12)?,
            reference_text: row.get(13)?,
            abnormal_status: row.get(14)?,
            detection_method: row.get(15)?,
            test_date: row.get(16)?,
            review_status: row.get(17)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn file_info(conn: &Connection, report_id: &str) -> AppResult<Option<ReportFileInfo>> {
    let mut stmt = conn.prepare(
        "SELECT id, original_filename, file_type, file_size, encrypted_file_hash,
                encryption_version, created_at
         FROM report_file WHERE report_id = ?1 ORDER BY created_at ASC LIMIT 1",
    )?;
    Ok(stmt
        .query_row([report_id], |row| {
            Ok(ReportFileInfo {
                id: row.get(0)?,
                original_filename: row.get(1)?,
                file_type: row.get(2)?,
                file_size: row.get(3)?,
                encrypted_file_hash: row.get(4)?,
                encryption_version: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .optional()?)
}

/// 报告详情：报告 + 成员 + 文件元数据 + 正式检测结果。
pub fn detail(conn: &Connection, report_id: &str) -> AppResult<ReportDetail> {
    let report = get(conn, report_id)?.ok_or_else(|| AppError::not_found("报告不存在或已被删除。"))?;
    let member = super::member::get(conn, &report.member_id)?;
    let file = file_info(conn, report_id)?;
    let rows = results(conn, report_id)?;
    let mut normal = 0;
    let mut abnormal = 0;
    let mut unknown = 0;
    for r in &rows {
        match r.abnormal_status.as_str() {
            "normal" => normal += 1,
            "high" | "low" | "abnormal" => abnormal += 1,
            _ => unknown += 1,
        }
    }
    let summary = ReportResultSummary {
        total: rows.len() as i64,
        normal,
        abnormal,
        unknown,
    };
    Ok(ReportDetail {
        report,
        member,
        file,
        results: rows,
        summary,
    })
}

pub struct NewReport<'a> {
    pub member_id: &'a str,
    pub report_name: &'a str,
    pub hospital_name: Option<String>,
    pub report_type: Option<String>,
    pub examination_date: Option<String>,
    pub file_hash: Option<String>,
    pub category_id: Option<&'a str>,
    pub import_status: &'a str,
    pub review_status: &'a str,
}

pub fn create(conn: &Connection, new: &NewReport<'_>) -> AppResult<String> {
    if super::member::get(conn, new.member_id)?.is_none() {
        return Err(AppError::not_found("所属家庭成员不存在。"));
    }
    if let Some(category_id) = new.category_id.filter(|v| !v.trim().is_empty()) {
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM examination_category WHERE id = ?1)",
            [category_id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            return Err(AppError::validation("报告所属分类不存在或已被删除。"));
        }
    }
    let id = utils::new_id();
    let now = utils::now_ms();
    conn.execute(
        "INSERT INTO medical_report
         (id, member_id, report_name, hospital_name, report_type, examination_date,
          report_file_id, import_status, review_status, remark, file_hash, category_id,
          created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, NULL, ?9, ?10, ?11, ?11)",
        params![
            id,
            new.member_id,
            new.report_name,
            new.hospital_name,
            utils::normalize_report_type(new.report_type.as_deref()),
            new.examination_date,
            new.import_status,
            new.review_status,
            new.file_hash,
            new.category_id,
            now
        ],
    )?;
    Ok(id)
}

pub fn attach_file(
    conn: &Connection,
    report_id: &str,
    file_id: &str,
    original_filename: &str,
    encrypted_path: &str,
    encrypted_hash: &str,
    file_type: &str,
    file_size: i64,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO report_file
         (id, report_id, original_filename, encrypted_path, encrypted_file_hash,
          file_type, file_size, encryption_version, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            file_id,
            report_id,
            original_filename,
            encrypted_path,
            encrypted_hash,
            file_type,
            file_size,
            crate::security::ENCRYPTION_VERSION,
            utils::now_ms()
        ],
    )?;
    conn.execute(
        "UPDATE medical_report SET report_file_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![file_id, utils::now_ms(), report_id],
    )?;
    Ok(())
}

pub fn update(conn: &Connection, report_id: &str, input: &ReportUpdateInput) -> AppResult<()> {
    let existing = get(conn, report_id)?
        .ok_or_else(|| AppError::not_found("报告不存在或已被删除。"))?;
    let name = match utils::clean_opt(input.report_name.clone()) {
        Some(v) => v,
        None => existing.report_name,
    };
    if name.chars().count() > 80 {
        return Err(AppError::validation("报告名称长度不能超过 80 个字符。"));
    }
    let exam_date = utils::clean_opt(input.examination_date.clone());
    if let Some(d) = &exam_date {
        // 前端日期选择器提交 YYYY-MM-DD HH:mm:ss，历史数据允许 YYYY-MM-DD。
        if !utils::is_valid_exam_date(d) {
            return Err(AppError::validation(
                "检查日期格式应为 YYYY-MM-DD 或 YYYY-MM-DD HH:mm:ss。",
            ));
        }
    }
    let report_type = match input.report_type.as_deref().map(str::trim) {
        Some(v) if !v.is_empty() => {
            if !utils::is_report_type(v) {
                return Err(AppError::validation(utils::report_type_hint()));
            }
            v.to_string()
        }
        _ => utils::normalize_report_type(existing.report_type.as_deref()).to_string(),
    };
    conn.execute(
        "UPDATE medical_report SET report_name = ?1, hospital_name = ?2, report_type = ?3,
                examination_date = ?4, remark = ?5, updated_at = ?6
         WHERE id = ?7",
        params![
            name,
            utils::clean_opt(input.hospital_name.clone()),
            report_type,
            exam_date,
            utils::clean_opt(input.remark.clone()),
            utils::now_ms(),
            report_id
        ],
    )?;
    // 结果表中的 test_date 跟随报告检查日期，保证趋势图横轴一致。
    conn.execute(
        "UPDATE examination_result SET test_date = (SELECT examination_date FROM medical_report WHERE id = ?1)
         WHERE report_id = ?1",
        [report_id],
    )?;
    Ok(())
}

/// 设置报告所属子分类；传 None 表示清空分类。
pub fn set_category(
    conn: &Connection,
    report_id: &str,
    category_id: Option<&str>,
) -> AppResult<()> {
    if get(conn, report_id)?.is_none() {
        return Err(AppError::not_found("报告不存在或已被删除。"));
    }
    let next = category_id.map(str::trim).filter(|v| !v.is_empty());
    if let Some(id) = next {
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM examination_category WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            return Err(AppError::validation("所选分类不存在或已被删除。"));
        }
    }
    conn.execute(
        "UPDATE medical_report SET category_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![next, utils::now_ms(), report_id],
    )?;
    Ok(())
}

/// 删除报告（级联删除检测结果与候选数据），返回需清理的加密文件路径。
pub fn delete(conn: &Connection, report_id: &str) -> AppResult<Vec<String>> {
    let mut paths = Vec::new();
    let mut stmt = conn.prepare("SELECT encrypted_path FROM report_file WHERE report_id = ?1")?;
    let rows = stmt.query_map([report_id], |row| row.get::<_, String>(0))?;
    for r in rows {
        paths.push(r?);
    }
    drop(stmt);
    let affected = conn.execute("DELETE FROM medical_report WHERE id = ?1", [report_id])?;
    if affected == 0 {
        return Err(AppError::not_found("报告不存在或已被删除。"));
    }
    Ok(paths)
}

/// 文件哈希去重：同一成员下相同明文哈希视为重复导入。
pub fn find_by_hash(conn: &Connection, member_id: &str, file_hash: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM medical_report WHERE member_id = ?1 AND file_hash = ?2",
            params![member_id, file_hash],
            |row| row.get::<_, String>(0),
        )
        .optional()?)
}

pub fn set_import_state(
    conn: &Connection,
    report_id: &str,
    import_status: &str,
    review_status: &str,
) -> AppResult<()> {
    conn.execute(
        "UPDATE medical_report SET import_status = ?1, review_status = ?2, updated_at = ?3 WHERE id = ?4",
        params![import_status, review_status, utils::now_ms(), report_id],
    )?;
    Ok(())
}

pub fn member_report_rows(conn: &Connection, member_id: &str, limit: i64) -> AppResult<Vec<MedicalReport>> {
    let sql = format!(
        "{REPORT_SELECT} WHERE r.member_id = ?1
         ORDER BY COALESCE(r.examination_date, '') DESC, r.created_at DESC LIMIT ?2"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![member_id, limit], map_report)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 按成员范围、检查日期与检查类型查询导出明细。
/// 使用 LEFT JOIN，确保没有识别到项目的报告（如影像/病理报告）也会出现在导出中。
pub fn export_detail_rows(
    conn: &Connection,
    query: &ExamDetailExportQuery,
) -> AppResult<Vec<ExamDetailRow>> {
    let scoped = ReportQuery {
        member_id: query.member_id.clone(),
        date_from: query.date_from.clone(),
        date_to: query.date_to.clone(),
        report_type: query.report_type.clone(),
        ..Default::default()
    };
    let (where_sql, args) = build_filters(&scoped);
    let sql = format!(
        "SELECT m.name, m.gender, COALESCE(r.examination_date, ''),
                COALESCE(r.report_type, '检验报告'), r.report_name, COALESCE(r.hospital_name, ''),
                COALESCE(c.name, '未分类'),
                COALESCE(i.standard_name, e.original_item_name, ''),
                COALESCE(e.result_text, ''), COALESCE(e.unit, ''),
                COALESCE(
                    e.reference_text,
                    CASE WHEN e.reference_min IS NOT NULL OR e.reference_max IS NOT NULL
                        THEN TRIM(COALESCE(CAST(e.reference_min AS TEXT), '') || '~'
                               || COALESCE(CAST(e.reference_max AS TEXT), ''))
                        ELSE ''
                    END,
                    ''
                ),
                COALESCE(e.abnormal_status, ''), COALESCE(r.remark, '')
         FROM medical_report r
         JOIN family_member m ON m.id = r.member_id
         LEFT JOIN examination_result e ON e.report_id = r.id
         LEFT JOIN examination_item i ON i.id = e.item_id
         LEFT JOIN examination_category c ON c.id = i.category_id
         {where_sql}
         ORDER BY m.name ASC, COALESCE(r.examination_date, '') DESC,
                  r.report_name ASC, COALESCE(i.standard_name, e.original_item_name, '') ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(ExamDetailRow {
            member_name: row.get(0)?,
            gender: row.get(1)?,
            examination_date: row.get(2)?,
            report_type: row.get(3)?,
            report_name: row.get(4)?,
            hospital_name: row.get(5)?,
            category_name: row.get(6)?,
            item_name: row.get(7)?,
            result_text: row.get(8)?,
            unit: row.get(9)?,
            reference_text: row.get(10)?,
            abnormal_status: row.get(11)?,
            remark: row.get(12)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// “做过的项目”：一份报告一行（不按检测项目展开），与明细使用相同的筛选条件。
///
/// 用途是回答“某年做过几次某类检查、什么时间、在哪家医院”，
/// 因此即使一份报告含数十个项目，也只产生一条记录。
pub fn export_report_rows(
    conn: &Connection,
    query: &ExamDetailExportQuery,
) -> AppResult<Vec<ReportRecordExportRow>> {
    let scoped = ReportQuery {
        member_id: query.member_id.clone(),
        date_from: query.date_from.clone(),
        date_to: query.date_to.clone(),
        report_type: query.report_type.clone(),
        ..Default::default()
    };
    let (where_sql, args) = build_filters(&scoped);
    let sql = format!(
        "SELECT m.name, r.report_name, COALESCE(r.hospital_name, ''), COALESCE(r.remark, ''),
                COALESCE(r.examination_date, ''), COALESCE(r.report_type, '检验报告')
         FROM medical_report r
         JOIN family_member m ON m.id = r.member_id
         {where_sql}
         ORDER BY m.name ASC, COALESCE(r.examination_date, '') DESC, r.report_name ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(ReportRecordExportRow {
            member_name: row.get(0)?,
            report_name: row.get(1)?,
            hospital_name: row.get(2)?,
            remark: row.get(3)?,
            examination_date: row.get(4)?,
            report_type: row.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn file_paths_all(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT encrypted_path FROM report_file")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use crate::database::migrations;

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
        for (id, name, date) in [
            ("r1", "血常规（检验）", "2024-11-30 08:15:00"),
            ("r2", "尿常规（检验）", "2024-11-30 09:16:00"),
        ] {
            conn.execute(
                "INSERT INTO medical_report
                 (id, member_id, report_name, hospital_name, report_type, examination_date,
                  import_status, review_status, created_at, updated_at)
                 VALUES (?1, 'm1', ?2, '河南省人民医院', '检验报告', ?3, 'completed', 'confirmed', 1, 1)",
                rusqlite::params![id, name, date],
            )
            .unwrap();
        }
        // r1 含 3 个项目、r2 含 1 个项目：按报告汇总后应只有 2 行。
        for (id, report_id, item) in [
            ("e1", "r1", "WBC"),
            ("e2", "r1", "RBC"),
            ("e3", "r1", "HGB"),
            ("e4", "r2", "COL"),
        ] {
            conn.execute(
                "INSERT INTO examination_result
                 (id, member_id, report_id, original_item_name, result_text, abnormal_status,
                  review_status, created_at, updated_at)
                 VALUES (?1, 'm1', ?2, ?3, '1', 'normal', 'confirmed', 1, 1)",
                rusqlite::params![id, report_id, item],
            )
            .unwrap();
        }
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

    #[test]
    fn export_one_row_per_report_not_per_item() {
        let conn = setup();
        let rows = export_report_rows(&conn, &query_items()).unwrap();
        assert_eq!(rows.len(), 2, "一份报告只应产生一条记录");
        assert_eq!(rows[0].report_name, "尿常规（检验）");
        assert_eq!(rows[1].report_name, "血常规（检验）");
        assert_eq!(rows[0].member_name, "费增芳");
    }

    #[test]
    fn export_respects_report_type_filter() {
        let conn = setup();
        let mut query = query_items();
        query.report_type = Some("医学影像".to_string());
        assert!(export_report_rows(&conn, &query).unwrap().is_empty());
    }

    #[test]
    fn list_abnormal_filter_supports_yes_and_no() {
        let conn = setup();
        conn.execute(
            "UPDATE examination_result SET abnormal_status = 'high' WHERE id = 'e1'",
            [],
        )
        .unwrap();
        let yes = ReportQuery {
            abnormal_only: Some(true),
            ..Default::default()
        };
        let no = ReportQuery {
            abnormal_only: Some(false),
            ..Default::default()
        };
        assert_eq!(list(&conn, &yes).unwrap().1, 1);
        assert_eq!(list(&conn, &no).unwrap().1, 1);
        assert_eq!(list(&conn, &ReportQuery::default()).unwrap().1, 2);
    }

    #[test]
    fn set_category_updates_report_level_classification() {
        let conn = setup();
        let cat: String = conn
            .query_row("SELECT id FROM examination_category LIMIT 1", [], |r| r.get(0))
            .unwrap();

        set_category(&conn, "r1", Some(&cat)).unwrap();
        let row = get(&conn, "r1").unwrap().unwrap();
        assert_eq!(row.category_id.as_deref(), Some(cat.as_str()));
        assert!(row.category_name.is_some(), "分类名应随 JOIN 一起返回");

        set_category(&conn, "r1", None).unwrap();
        assert_eq!(get(&conn, "r1").unwrap().unwrap().category_id, None);
        assert!(
            set_category(&conn, "r1", Some("cat_missing")).is_err(),
            "不存在的分类必须拒绝"
        );
    }
}
