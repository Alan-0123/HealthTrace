//! 前后端数据契约（DTO）。
//!
//! 所有结构体统一使用 camelCase 序列化，与前端 TypeScript 定义一一对应。
//! 注意：这里不包含任何数据库连接对象、SQL 语句或密钥材料。

use serde::{Deserialize, Serialize};

/* ---------------------------------- 通用 ---------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageResult<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NameCount {
    pub name: String,
    pub value: i64,
}

/* ---------------------------------- 应用状态 -------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub initialized: bool,
    pub unlocked: bool,
    pub cipher_version: Option<String>,
    pub schema_version: i64,
    pub app_version: String,
    pub data_dir: String,
    pub auto_lock_minutes: i64,
    pub member_count: Option<i64>,
    pub report_count: Option<i64>,
    pub last_backup_at: Option<String>,
    pub kdf_label: String,
    pub encryption_label: String,
}

/* ---------------------------------- 家庭成员 -------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyMember {
    pub id: String,
    pub name: String,
    pub gender: String,
    pub birthday: Option<String>,
    pub height: Option<f64>,
    pub weight: Option<f64>,
    pub blood_type: Option<String>,
    pub avatar_file_id: Option<String>,
    pub remark: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub report_count: i64,
    pub abnormal_count: i64,
    pub last_exam_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInput {
    pub name: String,
    pub gender: Option<String>,
    pub birthday: Option<String>,
    pub height: Option<f64>,
    pub weight: Option<f64>,
    pub blood_type: Option<String>,
    pub remark: Option<String>,
}

/* ---------------------------------- 报告 ---------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicalReport {
    pub id: String,
    pub member_id: String,
    pub member_name: String,
    pub report_name: String,
    pub hospital_name: Option<String>,
    pub report_type: Option<String>,
    pub examination_date: Option<String>,
    pub report_file_id: Option<String>,
    pub import_status: String,
    pub review_status: String,
    pub remark: Option<String>,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub file_type: Option<String>,
    pub item_count: i64,
    pub abnormal_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFileInfo {
    pub id: String,
    pub original_filename: String,
    pub file_type: String,
    pub file_size: i64,
    pub encrypted_file_hash: String,
    pub encryption_version: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFilePayload {
    pub filename: String,
    pub file_type: String,
    pub size: i64,
    pub data_base64: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamResultRow {
    pub id: String,
    pub member_id: String,
    pub report_id: String,
    pub item_id: Option<String>,
    pub item_name: String,
    pub abbreviation: Option<String>,
    pub category_name: Option<String>,
    pub original_item_name: String,
    pub result_value: Option<f64>,
    pub result_text: String,
    pub unit: Option<String>,
    pub reference_min: Option<f64>,
    pub reference_max: Option<f64>,
    pub reference_text: Option<String>,
    pub abnormal_status: String,
    pub detection_method: Option<String>,
    pub test_date: Option<String>,
    pub review_status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportResultSummary {
    pub total: i64,
    pub normal: i64,
    pub abnormal: i64,
    pub unknown: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportDetail {
    pub report: MedicalReport,
    pub member: Option<FamilyMember>,
    pub file: Option<ReportFileInfo>,
    pub results: Vec<ExamResultRow>,
    pub summary: ReportResultSummary,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportUpdateInput {
    pub report_name: Option<String>,
    pub hospital_name: Option<String>,
    pub report_type: Option<String>,
    pub examination_date: Option<String>,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReportQuery {
    pub member_id: Option<String>,
    pub keyword: Option<String>,
    pub hospital_name: Option<String>,
    pub report_type: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub abnormal_only: Option<bool>,
    pub import_status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFilterOptions {
    pub hospitals: Vec<String>,
    pub report_types: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExamDetailExportQuery {
    /// 为空表示全家庭视图，与报告列表 scope 一致。
    pub member_id: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub report_type: Option<String>,
    /// `details` = 明细数据；`items` = 做过的项目列表。
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamExportColumn {
    pub key: String,
    pub label: String,
    /// 固定列宽（px）；为空表示自动均分。用于“做过的项目”这类需要稳定对齐的表格。
    pub width: Option<u32>,
}

/// 通用导出网格：前端据此渲染 CSV / PDF / PNG / JPG，保证四种格式内容一致。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamExportPayload {
    pub content: String,
    pub columns: Vec<ExamExportColumn>,
    pub rows: Vec<Vec<String>>,
}

/// 「做过的项目」导出：一条记录对应一份报告（不按检测项目展开）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRecordExportRow {
    pub member_name: String,
    pub report_name: String,
    pub hospital_name: String,
    pub remark: String,
    pub examination_date: String,
    pub report_type: String,
}

/// CSV 明细行：每位成员每份检查的每个项目一行；无项目报告仍保留报告级信息。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamDetailRow {
    pub member_name: String,
    pub gender: String,
    pub examination_date: String,
    pub report_type: String,
    pub report_name: String,
    pub hospital_name: String,
    pub category_name: String,
    pub item_name: String,
    pub result_text: String,
    pub unit: String,
    pub reference_text: String,
    pub abnormal_status: String,
    pub remark: String,
}

/* ----------------------------- PDF sidecar ------------------------------ */

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSidecarPage {
    pub page_no: i64,
    pub text: String,
    pub meaningful_chars: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSidecarResult {
    pub engine: String,
    pub has_text_layer: bool,
    pub page_count: i64,
    pub pages: Vec<PdfSidecarPage>,
}

/* -------------------------------- OCR 候选 -------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateItem {
    pub id: String,
    pub candidate_id: String,
    pub seq: i64,
    pub page_no: i64,
    pub raw_text: String,
    pub item_name: String,
    pub item_code: Option<String>,
    pub standard_item_id: Option<String>,
    pub result_text: String,
    pub result_value: Option<f64>,
    pub unit: Option<String>,
    pub reference_min: Option<f64>,
    pub reference_max: Option<f64>,
    pub reference_text: Option<String>,
    pub abnormal_status: String,
    pub confidence: f64,
    pub edited: bool,
    pub confirmed: bool,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportCandidate {
    pub id: String,
    pub member_id: String,
    pub member_name: String,
    pub job_id: Option<String>,
    pub report_name: String,
    pub hospital_name: Option<String>,
    pub report_type: Option<String>,
    pub examination_date: Option<String>,
    pub page_count: i64,
    pub ocr_engine: String,
    pub status: String,
    pub raw_text_excerpt: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub items: Vec<CandidateItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateHeaderInput {
    pub report_name: Option<String>,
    pub hospital_name: Option<String>,
    pub report_type: Option<String>,
    pub examination_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateItemInput {
    pub item_name: String,
    pub item_code: Option<String>,
    pub result_text: String,
    pub abnormal_status: Option<String>,
    pub unit: Option<String>,
    pub reference_min: Option<f64>,
    pub reference_max: Option<f64>,
    pub reference_text: Option<String>,
    pub page_no: Option<i64>,
    pub remark: Option<String>,
    /// 复核页补充项目时指定：直接选用该字典项目（跳过名称匹配）。
    #[serde(default)]
    pub dictionary_item_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateItemPatch {
    pub item_name: Option<String>,
    pub item_code: Option<String>,
    pub result_text: Option<String>,
    pub unit: Option<String>,
    pub reference_min: Option<f64>,
    pub reference_max: Option<f64>,
    pub reference_text: Option<String>,
    pub page_no: Option<i64>,
    pub remark: Option<String>,
    pub confirmed: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub job_id: String,
    pub candidate_id: Option<String>,
    pub report_id: Option<String>,
    pub engine: String,
    pub status: String,
    pub item_count: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportJobRow {
    pub id: String,
    pub member_id: String,
    pub member_name: String,
    pub source_filename: String,
    pub file_type: String,
    pub status: String,
    pub progress: i64,
    pub engine: String,
    pub error_message: Option<String>,
    pub candidate_id: Option<String>,
    pub report_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmOutcome {
    pub report_id: String,
    pub result_count: i64,
    pub abnormal_count: i64,
}

/* -------------------------------- 检测项目字典 ------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamCategory {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub sort_order: i64,
    pub item_count: i64,
}

/// 新增字典分类输入。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamCategoryInput {
    pub name: String,
    pub parent_id: Option<String>,
    pub sort_order: Option<i64>,
}

/// 编辑字典分类输入。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamCategoryUpdate {
    pub name: String,
    pub parent_id: Option<String>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamItem {
    pub id: String,
    pub category_id: String,
    pub category_name: String,
    pub standard_name: String,
    pub english_name: Option<String>,
    pub abbreviation: Option<String>,
    pub aliases: Vec<String>,
    pub default_unit: Option<String>,
    pub default_reference_text: Option<String>,
    pub default_reference_min: Option<f64>,
    pub default_reference_max: Option<f64>,
    pub result_type: String,
    pub description: Option<String>,
    pub sort_order: i64,
}

/// 新增字典项目输入。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamItemInput {
    pub category_id: String,
    pub standard_name: String,
    pub english_name: Option<String>,
    pub abbreviation: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub default_unit: Option<String>,
    pub default_reference_text: Option<String>,
    pub default_reference_min: Option<f64>,
    pub default_reference_max: Option<f64>,
    pub result_type: Option<String>,
    pub description: Option<String>,
    pub sort_order: Option<i64>,
}

/// 编辑字典项目输入：None 表示不修改；文本字段传空字符串表示清空；aliases 传数组整体替换。
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExamItemPatch {
    pub category_id: Option<String>,
    pub standard_name: Option<String>,
    pub english_name: Option<String>,
    pub abbreviation: Option<String>,
    pub aliases: Option<Vec<String>>,
    pub default_unit: Option<String>,
    pub default_reference_text: Option<String>,
    pub default_reference_min: Option<f64>,
    pub default_reference_max: Option<f64>,
    pub result_type: Option<String>,
    pub description: Option<String>,
    pub sort_order: Option<i64>,
}

/* -------------------------------- 统计与分析 ------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthPoint {
    pub month: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbnormalRow {
    pub id: String,
    pub member_id: String,
    pub member_name: String,
    pub report_id: String,
    pub report_name: String,
    pub hospital_name: Option<String>,
    pub item_id: Option<String>,
    pub item_name: String,
    pub result_text: String,
    pub unit: Option<String>,
    pub reference_text: Option<String>,
    pub abnormal_status: String,
    pub test_date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbnormalityDetail {
    pub row: AbnormalRow,
    pub history: Vec<TrendPoint>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendPoint {
    pub date: String,
    pub value: f64,
    pub result_text: String,
    pub unit: Option<String>,
    pub reference_min: Option<f64>,
    pub reference_max: Option<f64>,
    pub abnormal_status: String,
    pub report_id: String,
    pub report_name: String,
    pub hospital_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorOption {
    pub item_id: String,
    pub item_name: String,
    pub abbreviation: Option<String>,
    pub category_name: Option<String>,
    pub units: Vec<String>,
    pub point_count: i64,
    pub last_date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendSeries {
    pub item_id: String,
    pub item_name: String,
    pub unit: String,
    pub available_units: Vec<String>,
    pub points: Vec<TrendPoint>,
    pub mixed_unit_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsOverview {
    pub scope_label: String,
    pub total_reports: i64,
    pub total_items: i64,
    pub total_abnormal: i64,
    pub yearly: Vec<NameCount>,
    pub monthly: Vec<MonthPoint>,
    pub by_type: Vec<NameCount>,
    pub by_category: Vec<NameCount>,
    pub by_hospital: Vec<NameCount>,
    pub abnormal_ranking: Vec<NameCount>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub date: String,
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub report_id: Option<String>,
    pub abnormal_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveView {
    pub member: FamilyMember,
    pub report_count: i64,
    pub abnormal_count: i64,
    pub normal_count: i64,
    pub timeline: Vec<ArchiveEntry>,
    pub abnormal_top: Vec<NameCount>,
}

/* --------------------------------- 备份 ---------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRecord {
    pub id: String,
    pub file_name: String,
    pub file_path: String,
    pub size: i64,
    pub sha256: String,
    pub includes_files: bool,
    pub report_count: i64,
    pub file_count: i64,
    pub status: String,
    pub created_at: i64,
}

/// 删除备份的结果：file_missing 表示磁盘文件原本就不存在（可能已被手动删除）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteBackupOutcome {
    pub file_missing: bool,
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub backup_dir: String,
    pub count: i64,
    pub total_size: i64,
    pub last_backup_at: Option<String>,
    pub last_backup_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupVerifyResult {
    pub valid: bool,
    pub file_name: String,
    pub size: i64,
    pub created_at: Option<String>,
    pub report_count: i64,
    pub file_count: i64,
    pub database_readable: bool,
    pub message: String,
}

/* --------------------------------- 提醒 ---------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReminder {
    pub id: String,
    pub member_id: Option<String>,
    pub title: String,
    pub remind_date: Option<String>,
    pub content: Option<String>,
    pub status: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderInput {
    pub member_id: Option<String>,
    pub title: String,
    pub remind_date: Option<String>,
    pub content: Option<String>,
}

/* --------------------------------- 设置 ---------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub auto_lock_minutes: i64,
    /// 界面字号缩放百分比（90–130），仅影响显示。
    pub ui_font_scale: i64,
    /// 界面主题：light / dark / system，仅影响显示。
    pub ui_theme: String,
    pub backup_dir: String,
    /// 自动备份触发时机：off / on_exit / weekly / monthly。
    pub auto_backup_mode: String,
    /// 自动备份保留份数（1–20）。
    pub auto_backup_keep: i64,
    /// 自动备份是否包含报告原始文件。
    pub auto_backup_include_files: bool,
    /// 关闭窗口行为：exit / minimize_to_tray。
    pub close_behavior: String,
    pub data_dir: String,
    pub app_version: String,
    pub cipher_version: Option<String>,
    pub schema_version: i64,
    pub kdf_label: String,
    pub encryption_label: String,
    pub offline_guarantee: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub auto_lock_minutes: Option<i64>,
    pub ui_font_scale: Option<i64>,
    pub ui_theme: Option<String>,
    pub backup_dir: Option<String>,
    pub auto_backup_mode: Option<String>,
    pub auto_backup_keep: Option<i64>,
    pub auto_backup_include_files: Option<bool>,
    pub close_behavior: Option<String>,
}

/* -------------------------------- 首页汇总 -------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSummary {
    pub scope_label: String,
    pub member_count: i64,
    pub report_count: i64,
    pub month_report_count: i64,
    pub normal_report_count: i64,
    pub abnormal_report_count: i64,
    pub abnormal_item_count: i64,
    pub pending_review_count: i64,
    pub monthly_trend: Vec<MonthPoint>,
    pub type_distribution: Vec<NameCount>,
    pub recent_reports: Vec<MedicalReport>,
    pub abnormal_alerts: Vec<AbnormalRow>,
    pub reminders: Vec<HealthReminder>,
    pub backup: BackupStatus,
}
