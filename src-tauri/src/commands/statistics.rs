//! 统计分析命令。

use crate::database::repository::{report as report_repo, statistics as stats};
use crate::errors::AppResult;
use crate::models::{
    AbnormalityDetail, AbnormalRow, ArchiveView, DashboardSummary, HealthReminder,
    IndicatorOption, PageResult, ReminderInput, StatsOverview, TrendSeries,
};
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn get_dashboard_summary(
    state: State<'_, Arc<AppState>>,
    member_id: Option<String>,
) -> AppResult<DashboardSummary> {
    let member_id = member_id.filter(|v| !v.trim().is_empty());
    let st = state.inner().clone();
    state.with_db(move |conn| {
        let counts = stats::dashboard_counts(conn, member_id.as_deref())?;
        let recent_reports = match member_id.as_deref() {
            Some(id) => report_repo::member_report_rows(conn, id, 5)?,
            None => {
                let query = crate::models::ReportQuery {
                    page: Some(1),
                    page_size: Some(5),
                    ..Default::default()
                };
                report_repo::list(conn, &query)?.0
            }
        };
        let (alerts, _) = stats::abnormal_list(
            conn,
            member_id.as_deref(),
            None,
            None,
            None,
            1,
            5,
        )?;
        let reminders = stats::reminders(conn, member_id.as_deref())?;
        let backup = super::backup::backup_status(&st, conn)?;
        let scope_label = match member_id.as_deref() {
            Some(id) => super::member::display_name(conn, id),
            None => "全家庭视图".to_string(),
        };
        Ok(DashboardSummary {
            scope_label,
            member_count: counts.member_count,
            report_count: counts.report_count,
            month_report_count: counts.month_report_count,
            normal_report_count: counts.normal_report_count,
            abnormal_report_count: counts.abnormal_report_count,
            abnormal_item_count: counts.abnormal_item_count,
            pending_review_count: counts.pending_review_count,
            monthly_trend: counts.monthly_trend,
            type_distribution: counts.type_distribution,
            recent_reports,
            abnormal_alerts: alerts,
            reminders,
            backup,
        })
    })
}

#[tauri::command]
pub fn get_indicator_options(
    state: State<'_, Arc<AppState>>,
    member_id: String,
) -> AppResult<Vec<IndicatorOption>> {
    state.with_db(|conn| stats::indicator_options(conn, &member_id))
}

#[tauri::command]
pub fn get_indicator_trend(
    state: State<'_, Arc<AppState>>,
    member_id: String,
    item_key: String,
    start_date: Option<String>,
    end_date: Option<String>,
    unit: Option<String>,
) -> AppResult<TrendSeries> {
    state.with_db(|conn| {
        stats::trend(
            conn,
            &member_id,
            &item_key,
            start_date.as_deref(),
            end_date.as_deref(),
            unit.as_deref(),
        )
    })
}

#[tauri::command]
pub fn get_stats_overview(
    state: State<'_, Arc<AppState>>,
    member_id: Option<String>,
) -> AppResult<StatsOverview> {
    let member_id = member_id.filter(|v| !v.trim().is_empty());
    state.with_db(|conn| stats::overview(conn, member_id.as_deref()))
}

#[tauri::command]
pub fn get_health_archive(
    state: State<'_, Arc<AppState>>,
    member_id: String,
) -> AppResult<ArchiveView> {
    state.with_db(|conn| stats::archive(conn, &member_id))
}

#[tauri::command]
pub fn get_reminders(
    state: State<'_, Arc<AppState>>,
    member_id: Option<String>,
) -> AppResult<Vec<HealthReminder>> {
    let member_id = member_id.filter(|v| !v.trim().is_empty());
    state.with_db(|conn| stats::reminders(conn, member_id.as_deref()))
}

#[tauri::command]
pub fn create_reminder(
    state: State<'_, Arc<AppState>>,
    data: ReminderInput,
) -> AppResult<String> {
    state.with_db(|conn| stats::create_reminder(conn, &data))
}

#[tauri::command]
pub fn delete_reminder(state: State<'_, Arc<AppState>>, reminder_id: String) -> AppResult<()> {
    state.with_db(|conn| stats::delete_reminder(conn, &reminder_id))
}

#[tauri::command]
pub fn get_abnormal_list(
    state: State<'_, Arc<AppState>>,
    member_id: Option<String>,
    item_key: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
) -> AppResult<PageResult<AbnormalRow>> {
    let page = page.unwrap_or(1).max(1);
    let page_size = page_size.unwrap_or(20).clamp(1, 200);
    let member_id = member_id.filter(|v| !v.trim().is_empty());
    state.with_db(|conn| {
        let (items, total) = stats::abnormal_list(
            conn,
            member_id.as_deref(),
            item_key.as_deref(),
            date_from.as_deref(),
            date_to.as_deref(),
            page,
            page_size,
        )?;
        Ok(PageResult {
            items,
            total,
            page,
            page_size,
        })
    })
}

#[tauri::command]
pub fn get_abnormal_detail(
    state: State<'_, Arc<AppState>>,
    row_id: String,
) -> AppResult<AbnormalityDetail> {
    state.with_db(|conn| {
        let row = conn
            .query_row(
                "SELECT e.id, e.member_id, m.name, e.report_id, r.report_name, r.hospital_name,
                        e.item_id, COALESCE(i.standard_name, e.original_item_name), e.result_text,
                        e.unit, e.reference_text, e.abnormal_status, e.test_date
                 FROM examination_result e
                 JOIN family_member m ON m.id = e.member_id
                 JOIN medical_report r ON r.id = e.report_id
                 LEFT JOIN examination_item i ON i.id = e.item_id
                 WHERE e.id = ?1",
                [&row_id],
                |row| {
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
                },
            )
            .map_err(|_| crate::errors::AppError::not_found("异常记录不存在。"))?;

        let history = stats::abnormal_history(
            conn,
            &row.member_id,
            row.item_id.as_deref(),
            &row.item_name,
        )?
        .points;
        Ok(AbnormalityDetail::new(row, history))
    })
}
