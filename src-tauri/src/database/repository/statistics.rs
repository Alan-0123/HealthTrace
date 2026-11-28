//! 统计分析仓储层：首页概览、指标趋势、异常追踪、健康档案。
//!
//! 所有统计都以 `member_id` 为隔离条件；未指定成员时才跨成员汇总，且汇总结果不混合个人指标趋势。

use crate::errors::AppResult;
use crate::models::{
    AbnormalityDetail, AbnormalRow, ArchiveEntry, ArchiveView, HealthReminder, IndicatorOption,
    MonthPoint, NameCount, StatsOverview, TrendPoint, TrendSeries,
};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};

fn month_start_ms() -> i64 {
    use chrono::Datelike;
    let now = chrono::Local::now();
    chrono::NaiveDate::from_ymd_opt(now.year(), now.month(), 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|dt| dt.and_local_timezone(chrono::Local).single())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

fn months_ago_label(months: u32) -> String {
    use chrono::Datelike;
    let now = chrono::Local::now();
    let naive = now.date_naive();
    let target = naive
        .with_day(1)
        .and_then(|d| d.checked_sub_months(chrono::Months::new(months)))
        .unwrap_or(naive);
    format!("{:04}-{:02}", target.year(), target.month())
}

/* ------------------------------- 首页概览 ------------------------------- */

pub struct DashboardCounts {
    pub member_count: i64,
    pub report_count: i64,
    pub month_report_count: i64,
    pub normal_report_count: i64,
    pub abnormal_report_count: i64,
    pub abnormal_item_count: i64,
    pub pending_review_count: i64,
    pub monthly_trend: Vec<MonthPoint>,
    pub type_distribution: Vec<NameCount>,
}

pub fn dashboard_counts(conn: &Connection, member_id: Option<&str>) -> AppResult<DashboardCounts> {
    let member_count: i64 = conn.query_row("SELECT COUNT(*) FROM family_member", [], |r| r.get(0))?;
    let scope = member_id;

    let report_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM medical_report WHERE (?1 IS NULL OR member_id = ?1)",
        params![scope],
        |r| r.get(0),
    )?;
    let month_report_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM medical_report WHERE (?1 IS NULL OR member_id = ?1) AND created_at >= ?2",
        params![scope, month_start_ms()],
        |r| r.get(0),
    )?;
    let abnormal_report_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM medical_report r WHERE (?1 IS NULL OR r.member_id = ?1)
           AND EXISTS (SELECT 1 FROM examination_result e WHERE e.report_id = r.id
                        AND e.abnormal_status IN ('high','low','abnormal'))",
        params![scope],
        |r| r.get(0),
    )?;
    let normal_report_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM medical_report r WHERE (?1 IS NULL OR r.member_id = ?1)
           AND EXISTS (SELECT 1 FROM examination_result e WHERE e.report_id = r.id)
           AND NOT EXISTS (SELECT 1 FROM examination_result e WHERE e.report_id = r.id
                            AND e.abnormal_status IN ('high','low','abnormal'))",
        params![scope],
        |r| r.get(0),
    )?;
    let abnormal_item_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM examination_result
         WHERE (?1 IS NULL OR member_id = ?1) AND abnormal_status IN ('high','low','abnormal')",
        params![scope],
        |r| r.get(0),
    )?;
    let pending_review_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM report_candidate WHERE status = 'reviewing'
           AND (?1 IS NULL OR member_id = ?1)",
        params![scope],
        |r| r.get(0),
    )?;

    let since = format!("{}-01", months_ago_label(11));
    let mut stmt = conn.prepare(
        "SELECT substr(examination_date, 1, 7) AS m, COUNT(*)
         FROM medical_report
         WHERE examination_date IS NOT NULL AND examination_date >= ?2
           AND (?1 IS NULL OR member_id = ?1)
         GROUP BY m ORDER BY m ASC",
    )?;
    let rows = stmt.query_map(params![scope, since], |row| {
        Ok(MonthPoint {
            month: row.get(0)?,
            count: row.get(1)?,
        })
    })?;
    let mut monthly_trend = Vec::new();
    for r in rows {
        monthly_trend.push(r?);
    }

    let mut stmt = conn.prepare(
        "SELECT COALESCE(NULLIF(TRIM(report_type), ''), '未分类') AS t, COUNT(*)
         FROM medical_report WHERE (?1 IS NULL OR member_id = ?1)
         GROUP BY t ORDER BY COUNT(*) DESC",
    )?;
    let rows = stmt.query_map(params![scope], |row| {
        Ok(NameCount {
            name: row.get(0)?,
            value: row.get(1)?,
        })
    })?;
    let mut type_distribution = Vec::new();
    for r in rows {
        type_distribution.push(r?);
    }

    Ok(DashboardCounts {
        member_count,
        report_count,
        month_report_count,
        normal_report_count,
        abnormal_report_count,
        abnormal_item_count,
        pending_review_count,
        monthly_trend,
        type_distribution,
    })
}

/* ------------------------------- 指标趋势 ------------------------------- */

pub fn indicator_options(conn: &Connection, member_id: &str) -> AppResult<Vec<IndicatorOption>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(i.id, 'orig:' || e.original_item_name) AS key,
                COALESCE(i.standard_name, e.original_item_name) AS name,
                i.abbreviation,
                c.name,
                GROUP_CONCAT(DISTINCT COALESCE(NULLIF(TRIM(e.unit), ''), '—')) AS units,
                COUNT(*) AS cnt,
                MAX(e.test_date) AS last_date
         FROM examination_result e
         LEFT JOIN examination_item i ON i.id = e.item_id
         LEFT JOIN examination_category c ON c.id = i.category_id
         WHERE e.member_id = ?1
         GROUP BY key, name
         ORDER BY cnt DESC, name ASC",
    )?;
    let rows = stmt.query_map([member_id], |row| {
        let units: Option<String> = row.get(4)?;
        Ok(IndicatorOption {
            item_id: row.get(0)?,
            item_name: row.get(1)?,
            abbreviation: row.get(2)?,
            category_name: row.get(3)?,
            units: units
                .map(|u| u.split(',').map(|s| s.to_string()).collect())
                .unwrap_or_default(),
            point_count: row.get(5)?,
            last_date: row.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn trend(
    conn: &Connection,
    member_id: &str,
    item_key: &str,
    start: Option<&str>,
    end: Option<&str>,
    unit: Option<&str>,
) -> AppResult<TrendSeries> {
    // item_key 可能是字典 ID，也可能是 "orig:原始名称"（未映射项目）。
    let is_original = item_key.starts_with("orig:");
    let key_value = item_key.trim_start_matches("orig:").to_string();

    let mut units: Vec<String> = Vec::new();
    {
        let sql = if is_original {
            "SELECT DISTINCT COALESCE(NULLIF(TRIM(unit), ''), '—') FROM examination_result
             WHERE member_id = ?1 AND original_item_name = ?2"
        } else {
            "SELECT DISTINCT COALESCE(NULLIF(TRIM(unit), ''), '—') FROM examination_result
             WHERE member_id = ?1 AND item_id = ?2"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![member_id, key_value], |row| row.get::<_, String>(0))?;
        for r in rows {
            units.push(r?);
        }
        units.sort();
    }

    let selected_unit = unit
        .map(|u| u.to_string())
        .or_else(|| units.first().cloned())
        .unwrap_or_else(|| "—".to_string());

    let item_name: String = if is_original {
        key_value.clone()
    } else {
        conn.query_row(
            "SELECT standard_name FROM examination_item WHERE id = ?1",
            [&key_value],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(|| key_value.clone())
    };

    let mut sql = String::from(
        "SELECT e.test_date, e.result_value, e.result_text, e.unit, e.reference_min, e.reference_max,
                e.abnormal_status, r.id, r.report_name, r.hospital_name
         FROM examination_result e
         JOIN medical_report r ON r.id = e.report_id
         WHERE e.member_id = ?1 AND e.result_value IS NOT NULL",
    );
    let mut args: Vec<Value> = vec![Value::Text(member_id.to_string())];
    if is_original {
        sql.push_str(" AND e.original_item_name = ?");
    } else {
        sql.push_str(" AND e.item_id = ?");
    }
    args.push(Value::Text(key_value.clone()));
    sql.push_str(" AND COALESCE(NULLIF(TRIM(e.unit), ''), '—') = ?");
    args.push(Value::Text(selected_unit.clone()));
    if let Some(s) = start.filter(|v| !v.is_empty()) {
        sql.push_str(" AND e.test_date >= ?");
        args.push(Value::Text(s.to_string()));
    }
    if let Some(e) = end.filter(|v| !v.is_empty()) {
        sql.push_str(" AND e.test_date <= ?");
        args.push(Value::Text(e.to_string()));
    }
    sql.push_str(" ORDER BY e.test_date ASC, r.created_at ASC");

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(TrendPoint {
            date: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
            value: row.get(1)?,
            result_text: row.get(2)?,
            unit: row.get(3)?,
            reference_min: row.get(4)?,
            reference_max: row.get(5)?,
            abnormal_status: row.get(6)?,
            report_id: row.get(7)?,
            report_name: row.get(8)?,
            hospital_name: row.get(9)?,
        })
    })?;
    let mut points = Vec::new();
    for r in rows {
        points.push(r?);
    }

    let note = if units.len() > 1 {
        Some(format!(
            "该指标存在 {} 种单位（{}），为避免不可靠换算，图表仅展示所选单位的数据。",
            units.len(),
            units.join(" / ")
        ))
    } else {
        None
    };

    Ok(TrendSeries {
        item_id: item_key.to_string(),
        item_name,
        unit: selected_unit,
        available_units: units,
        points,
        mixed_unit_note: note,
    })
}

/* ------------------------------- 异常追踪 ------------------------------- */

pub fn abnormal_list(
    conn: &Connection,
    member_id: Option<&str>,
    item_key: Option<&str>,
    date_from: Option<&str>,
    date_to: Option<&str>,
    page: i64,
    page_size: i64,
) -> AppResult<(Vec<AbnormalRow>, i64)> {
    let mut where_sql = String::from(
        " WHERE e.abnormal_status IN ('high','low','abnormal')",
    );
    let mut args: Vec<Value> = Vec::new();
    if let Some(m) = member_id {
        where_sql.push_str(" AND e.member_id = ?");
        args.push(Value::Text(m.to_string()));
    }
    if let Some(k) = item_key.filter(|v| !v.is_empty()) {
        if let Some(name) = k.strip_prefix("orig:") {
            where_sql.push_str(" AND e.original_item_name = ?");
            args.push(Value::Text(name.to_string()));
        } else {
            where_sql.push_str(" AND e.item_id = ?");
            args.push(Value::Text(k.to_string()));
        }
    }
    if let Some(f) = date_from.filter(|v| !v.is_empty()) {
        where_sql.push_str(" AND e.test_date >= ?");
        args.push(Value::Text(f.to_string()));
    }
    if let Some(t) = date_to.filter(|v| !v.is_empty()) {
        where_sql.push_str(" AND e.test_date <= ?");
        args.push(Value::Text(t.to_string()));
    }

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM examination_result e{where_sql}"),
        params_from_iter(args.iter()),
        |row| row.get(0),
    )?;

    let sql = format!(
        "SELECT e.id, e.member_id, m.name, e.report_id, r.report_name, r.hospital_name,
                e.item_id, COALESCE(i.standard_name, e.original_item_name), e.result_text, e.unit,
                e.reference_text, e.abnormal_status, e.test_date
         FROM examination_result e
         JOIN family_member m ON m.id = e.member_id
         JOIN medical_report r ON r.id = e.report_id
         LEFT JOIN examination_item i ON i.id = e.item_id
         {where_sql}
         ORDER BY COALESCE(e.test_date, '') DESC, e.created_at DESC
         LIMIT ? OFFSET ?"
    );
    let mut paged_args = args.clone();
    paged_args.push(Value::Integer(page_size));
    paged_args.push(Value::Integer((page - 1).max(0) * page_size));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(paged_args.iter()), |row| {
        Ok(AbnormalRow {
            id: row.get(0)?,
            member_id: row.get(1)?,
            member_name: row.get(2)?,
            report_id: row.get(3)?,
            report_name: row.get(4)?,
            hospital_name: row.get(5)?,
            item_id: row.get(6)?,
            item_name: row.get(7)?,
            result_text: row.get(8)?,
            unit: row.get(9)?,
            reference_text: row.get(10)?,
            abnormal_status: row.get(11)?,
            test_date: row.get(12)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok((out, total))
}

pub fn abnormal_history(
    conn: &Connection,
    member_id: &str,
    item_id: Option<&str>,
    original_name: &str,
) -> AppResult<AbnormalDetailBundle> {
    let mut sql = String::from(
        "SELECT e.test_date, e.result_value, e.result_text, e.unit, e.reference_min, e.reference_max,
                e.abnormal_status, r.id, r.report_name, r.hospital_name
         FROM examination_result e
         JOIN medical_report r ON r.id = e.report_id
         WHERE e.member_id = ?1 AND e.result_value IS NOT NULL",
    );
    let mut args: Vec<Value> = vec![Value::Text(member_id.to_string())];
    if let Some(id) = item_id.filter(|v| !v.is_empty()) {
        sql.push_str(" AND e.item_id = ?");
        args.push(Value::Text(id.to_string()));
    } else {
        sql.push_str(" AND e.original_item_name = ?");
        args.push(Value::Text(original_name.to_string()));
    }
    sql.push_str(" ORDER BY e.test_date ASC");

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(TrendPoint {
            date: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
            value: row.get(1)?,
            result_text: row.get(2)?,
            unit: row.get(3)?,
            reference_min: row.get(4)?,
            reference_max: row.get(5)?,
            abnormal_status: row.get(6)?,
            report_id: row.get(7)?,
            report_name: row.get(8)?,
            hospital_name: row.get(9)?,
        })
    })?;
    let mut points = Vec::new();
    for r in rows {
        points.push(r?);
    }
    Ok(AbnormalDetailBundle { points })
}

pub struct AbnormalDetailBundle {
    pub points: Vec<TrendPoint>,
}

impl AbnormalityDetail {
    pub fn new(row: AbnormalRow, history: Vec<TrendPoint>) -> Self {
        Self { row, history }
    }
}

/* ------------------------------- 统计概览 ------------------------------- */

pub fn overview(conn: &Connection, member_id: Option<&str>) -> AppResult<StatsOverview> {
    let scope = member_id;
    let total_reports: i64 = conn.query_row(
        "SELECT COUNT(*) FROM medical_report WHERE (?1 IS NULL OR member_id = ?1)",
        params![scope],
        |r| r.get(0),
    )?;
    let total_items: i64 = conn.query_row(
        "SELECT COUNT(*) FROM examination_result WHERE (?1 IS NULL OR member_id = ?1)",
        params![scope],
        |r| r.get(0),
    )?;
    let total_abnormal: i64 = conn.query_row(
        "SELECT COUNT(*) FROM examination_result
         WHERE (?1 IS NULL OR member_id = ?1) AND abnormal_status IN ('high','low','abnormal')",
        params![scope],
        |r| r.get(0),
    )?;

    let mut yearly = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT substr(examination_date, 1, 4) AS y, COUNT(*) FROM medical_report
         WHERE examination_date IS NOT NULL AND (?1 IS NULL OR member_id = ?1)
         GROUP BY y ORDER BY y DESC",
    )?;
    for r in stmt.query_map(params![scope], |row| {
        Ok(NameCount {
            name: format!("{} 年", row.get::<_, String>(0)?),
            value: row.get(1)?,
        })
    })? {
        yearly.push(r?);
    }

    let since = format!("{}-01", months_ago_label(11));
    let mut monthly = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT substr(examination_date, 1, 7) AS m, COUNT(*) FROM medical_report
         WHERE examination_date IS NOT NULL AND examination_date >= ?2
           AND (?1 IS NULL OR member_id = ?1)
         GROUP BY m ORDER BY m ASC",
    )?;
    for r in stmt.query_map(params![scope, since], |row| {
        Ok(MonthPoint {
            month: row.get(0)?,
            count: row.get(1)?,
        })
    })? {
        monthly.push(r?);
    }

    let mut by_type = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT COALESCE(NULLIF(TRIM(report_type), ''), '未分类'), COUNT(*) FROM medical_report
         WHERE (?1 IS NULL OR member_id = ?1) GROUP BY 1 ORDER BY 2 DESC",
    )?;
    for r in stmt.query_map(params![scope], |row| {
        Ok(NameCount {
            name: row.get(0)?,
            value: row.get(1)?,
        })
    })? {
        by_type.push(r?);
    }

    let mut by_category = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT COALESCE(c.name, '未分类'), COUNT(*)
         FROM medical_report r
         LEFT JOIN examination_category c ON c.id = r.category_id
         WHERE (?1 IS NULL OR r.member_id = ?1)
         GROUP BY 1 ORDER BY 2 DESC",
    )?;
    for r in stmt.query_map(params![scope], |row| {
        Ok(NameCount {
            name: row.get(0)?,
            value: row.get(1)?,
        })
    })? {
        by_category.push(r?);
    }

    let mut by_hospital = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT COALESCE(NULLIF(TRIM(hospital_name), ''), '未填写'), COUNT(*) FROM medical_report
         WHERE (?1 IS NULL OR member_id = ?1) GROUP BY 1 ORDER BY 2 DESC",
    )?;
    for r in stmt.query_map(params![scope], |row| {
        Ok(NameCount {
            name: row.get(0)?,
            value: row.get(1)?,
        })
    })? {
        by_hospital.push(r?);
    }

    let mut abnormal_ranking = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT COALESCE(i.standard_name, e.original_item_name) AS nm, COUNT(*) AS c
         FROM examination_result e
         LEFT JOIN examination_item i ON i.id = e.item_id
         WHERE e.abnormal_status IN ('high','low','abnormal') AND (?1 IS NULL OR e.member_id = ?1)
         GROUP BY nm ORDER BY c DESC LIMIT 10",
    )?;
    for r in stmt.query_map(params![scope], |row| {
        Ok(NameCount {
            name: row.get(0)?,
            value: row.get(1)?,
        })
    })? {
        abnormal_ranking.push(r?);
    }

    let scope_label = match member_id {
        Some(_) => "当前成员".to_string(),
        None => "全家庭".to_string(),
    };

    Ok(StatsOverview {
        scope_label,
        total_reports,
        total_items,
        total_abnormal,
        yearly,
        monthly,
        by_type,
        by_category,
        by_hospital,
        abnormal_ranking,
    })
}

/* ------------------------------- 健康档案 ------------------------------- */

pub fn archive(conn: &Connection, member_id: &str) -> AppResult<ArchiveView> {
    let member = super::member::get_or_err(conn, member_id)?;
    let mut timeline: Vec<ArchiveEntry> = Vec::new();

    let mut stmt = conn.prepare(
        "SELECT r.id, COALESCE(r.examination_date, ''), r.report_name,
                COALESCE(r.hospital_name, '未填写医院'),
                (SELECT COUNT(*) FROM examination_result e WHERE e.report_id = r.id
                   AND e.abnormal_status IN ('high','low','abnormal'))
         FROM medical_report r WHERE r.member_id = ?1
         ORDER BY COALESCE(r.examination_date, '') DESC, r.created_at DESC",
    )?;
    for row in stmt.query_map([member_id], |row| {
        let abnormal: i64 = row.get(4)?;
        Ok(ArchiveEntry {
            date: row.get::<_, String>(1)?,
            kind: "report".into(),
            title: row.get(2)?,
            subtitle: if abnormal > 0 {
                format!("{} · {} 项异常", row.get::<_, String>(3)?, abnormal)
            } else {
                row.get::<_, String>(3)?
            },
            report_id: Some(row.get(0)?),
            abnormal_count: abnormal,
        })
    })? {
        timeline.push(row?);
    }

    let mut stmt = conn.prepare(
        "SELECT title, COALESCE(remind_date, ''), COALESCE(content, '')
         FROM health_reminder WHERE member_id = ?1 ORDER BY COALESCE(remind_date, '') DESC",
    )?;
    for row in stmt.query_map([member_id], |row| {
        Ok(ArchiveEntry {
            date: row.get::<_, String>(1)?,
            kind: "reminder".into(),
            title: row.get(0)?,
            subtitle: row.get(2)?,
            report_id: None,
            abnormal_count: 0,
        })
    })? {
        timeline.push(row?);
    }

    timeline.sort_by(|a, b| b.date.cmp(&a.date));

    let report_count = member.report_count;
    let abnormal_count = conn.query_row(
        "SELECT COUNT(DISTINCT report_id) FROM examination_result
         WHERE member_id = ?1 AND abnormal_status IN ('high','low','abnormal')",
        [member_id],
        |r| r.get::<_, i64>(0),
    )?;
    let normal_count = (report_count - abnormal_count).max(0);

    let mut abnormal_top = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT COALESCE(i.standard_name, e.original_item_name), COUNT(*)
         FROM examination_result e LEFT JOIN examination_item i ON i.id = e.item_id
         WHERE e.member_id = ?1 AND e.abnormal_status IN ('high','low','abnormal')
         GROUP BY 1 ORDER BY 2 DESC LIMIT 6",
    )?;
    for r in stmt.query_map([member_id], |row| {
        Ok(NameCount {
            name: row.get(0)?,
            value: row.get(1)?,
        })
    })? {
        abnormal_top.push(r?);
    }

    Ok(ArchiveView {
        member,
        report_count,
        abnormal_count,
        normal_count,
        timeline,
        abnormal_top,
    })
}

/* ------------------------------- 提醒 ------------------------------- */

pub fn reminders(conn: &Connection, member_id: Option<&str>) -> AppResult<Vec<HealthReminder>> {
    let mut stmt = conn.prepare(
        "SELECT id, member_id, title, remind_date, content, status, created_at
         FROM health_reminder
         WHERE (?1 IS NULL OR member_id = ?1 OR member_id IS NULL)
         ORDER BY COALESCE(remind_date, '9999-12-31') ASC LIMIT 50",
    )?;
    let rows = stmt.query_map(params![member_id], |row| {
        Ok(HealthReminder {
            id: row.get(0)?,
            member_id: row.get(1)?,
            title: row.get(2)?,
            remind_date: row.get(3)?,
            content: row.get(4)?,
            status: row.get(5)?,
            created_at: row.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn create_reminder(
    conn: &Connection,
    input: &crate::models::ReminderInput,
) -> AppResult<String> {
    let title = input.title.trim();
    if title.is_empty() {
        return Err(crate::errors::AppError::validation("提醒标题不能为空。"));
    }
    if let Some(d) = input.remind_date.as_deref().filter(|v| !v.is_empty()) {
        if !crate::utils::is_valid_date(d) {
            return Err(crate::errors::AppError::validation(
                "提醒日期格式应为 YYYY-MM-DD。",
            ));
        }
    }
    let id = crate::utils::new_id();
    conn.execute(
        "INSERT INTO health_reminder (id, member_id, title, remind_date, content, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
        params![
            id,
            input.member_id,
            title,
            input.remind_date,
            input.content,
            crate::utils::now_ms()
        ],
    )?;
    Ok(id)
}

pub fn delete_reminder(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM health_reminder WHERE id = ?1", [id])?;
    Ok(())
}
