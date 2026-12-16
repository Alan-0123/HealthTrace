/**
 * 前后端数据契约（与 src-tauri/src/models 一一对应）。
 * 前端只持有内存中的临时数据，不写入任何浏览器持久化存储。
 */

export interface ApiError {
  code: string;
  message: string;
}

export interface PageResult<T> {
  items: T[];
  total: number;
  page: number;
  pageSize: number;
}

export interface NameCount {
  name: string;
  value: number;
}

export interface AppStatus {
  initialized: boolean;
  unlocked: boolean;
  cipherVersion: string | null;
  schemaVersion: number;
  appVersion: string;
  dataDir: string;
  autoLockMinutes: number;
  memberCount: number | null;
  reportCount: number | null;
  lastBackupAt: string | null;
  kdfLabel: string;
  encryptionLabel: string;
}

export type Gender = 'male' | 'female' | 'unknown';

export interface FamilyMember {
  id: string;
  name: string;
  gender: Gender;
  birthday: string | null;
  height: number | null;
  weight: number | null;
  bloodType: string | null;
  avatarFileId: string | null;
  remark: string | null;
  createdAt: number;
  updatedAt: number;
  reportCount: number;
  abnormalCount: number;
  lastExamDate: string | null;
}

export interface MemberInput {
  name: string;
  gender?: Gender;
  birthday?: string | null;
  height?: number | null;
  weight?: number | null;
  bloodType?: string | null;
  remark?: string | null;
}

export interface DeleteMemberResult {
  deletedReports: number;
  deletedFiles: number;
}

export interface MedicalReport {
  id: string;
  memberId: string;
  memberName: string;
  reportName: string;
  hospitalName: string | null;
  reportType: string | null;
  examinationDate: string | null;
  reportFileId: string | null;
  importStatus: string;
  reviewStatus: string;
  remark: string | null;
  categoryId: string | null;
  categoryName: string | null;
  fileType: string | null;
  itemCount: number;
  abnormalCount: number;
  createdAt: number;
  updatedAt: number;
}

export interface ReportFileInfo {
  id: string;
  originalFilename: string;
  fileType: string;
  fileSize: number;
  encryptedFileHash: string;
  encryptionVersion: string;
  createdAt: number;
}

export interface ReportFilePayload {
  filename: string;
  fileType: string;
  size: number;
  dataBase64: string;
}

export type AbnormalStatus = 'normal' | 'high' | 'low' | 'abnormal' | 'unknown';

export interface ExamResultRow {
  id: string;
  memberId: string;
  reportId: string;
  itemId: string | null;
  itemName: string;
  abbreviation: string | null;
  categoryName: string | null;
  originalItemName: string;
  resultValue: number | null;
  resultText: string;
  unit: string | null;
  referenceMin: number | null;
  referenceMax: number | null;
  referenceText: string | null;
  abnormalStatus: AbnormalStatus;
  detectionMethod: string | null;
  testDate: string | null;
  reviewStatus: string;
}

export interface ReportResultSummary {
  total: number;
  normal: number;
  abnormal: number;
  unknown: number;
}

export interface ReportDetail {
  report: MedicalReport;
  member: FamilyMember | null;
  file: ReportFileInfo | null;
  results: ExamResultRow[];
  summary: ReportResultSummary;
}

/**
 * 检查类型 = 报告类型，五类；所有筛选、展示与导出使用同一枚举。
 * - 检验报告：大量项目与参考值，适合自动解析入库（pdfplumber）；
 * - 医学影像：彩超 / CT / MRI 等，文字结论 + 附图；
 * - 功能检查：心电图等，波形图 + 诊断结论；
 * - 病理诊断：镜下描述与免疫组化；
 * - 其他检查：兜底类型。
 */
export type ReportType =
  | '检验报告'
  | '医学影像'
  | '功能检查'
  | '病理诊断'
  | '其他检查';

export const REPORT_TYPES: ReportType[] = [
  '检验报告',
  '医学影像',
  '功能检查',
  '病理诊断',
  '其他检查',
];

export interface ReportQuery {
  memberId?: string | null;
  keyword?: string | null;
  hospitalName?: string | null;
  reportType?: ReportType | string | null;
  dateFrom?: string | null;
  dateTo?: string | null;
  abnormalOnly?: boolean | null;
  importStatus?: string | null;
  page?: number;
  pageSize?: number;
}

/** 导出内容：明细数据 / 做过的项目列表。 */
export type ExportContent = 'details' | 'items';

/** 导出格式：CSV 由后端写入，PDF / PNG / JPG 由前端用同一份网格生成。 */
export type ExportFormat = 'csv' | 'pdf' | 'png' | 'jpg';

/** 按检查日期与检查类型导出检查明细的筛选条件。 */
export interface ExamDetailExportQuery {
  memberId?: string | null;
  dateFrom?: string | null;
  dateTo?: string | null;
  reportType?: ReportType | string | null;
  content?: ExportContent;
}

export interface ExamExportColumn {
  key: string;
  label: string;
  /** 固定列宽（px）；为空表示自动均分。 */
  width?: number | null;
}

export interface ExamExportPayload {
  content: ExportContent;
  columns: ExamExportColumn[];
  rows: string[][];
}

export interface ReportFilterOptions {
  hospitals: string[];
  reportTypes: ReportType[];
}

export interface ReportUpdateInput {
  reportName?: string | null;
  hospitalName?: string | null;
  reportType?: ReportType | null;
  examinationDate?: string | null;
  remark?: string | null;
}

export interface CandidateItem {
  id: string;
  candidateId: string;
  seq: number;
  pageNo: number;
  rawText: string;
  itemName: string;
  itemCode: string | null;
  standardItemId: string | null;
  resultText: string;
  resultValue: number | null;
  unit: string | null;
  referenceMin: number | null;
  referenceMax: number | null;
  referenceText: string | null;
  abnormalStatus: AbnormalStatus;
  confidence: number;
  edited: boolean;
  confirmed: boolean;
  remark: string | null;
}

export interface ReportCandidate {
  id: string;
  memberId: string;
  memberName: string;
  jobId: string | null;
  reportName: string;
  hospitalName: string | null;
  reportType: string | null;
  examinationDate: string | null;
  pageCount: number;
  ocrEngine: string;
  status: string;
  rawTextExcerpt: string;
  createdAt: number;
  updatedAt: number;
  items: CandidateItem[];
}

export interface CandidateHeaderInput {
  reportName?: string | null;
  hospitalName?: string | null;
  reportType?: ReportType | null;
  examinationDate?: string | null;
}

export interface CandidateItemInput {
  itemName: string;
  itemCode?: string | null;
  resultText: string;
  abnormalStatus?: string | null;
  unit?: string | null;
  referenceMin?: number | null;
  referenceMax?: number | null;
  referenceText?: string | null;
  pageNo?: number | null;
  remark?: string | null;
  /** 复核页补充项目时指定：直接选用该字典项目。 */
  dictionaryItemId?: string | null;
}

export interface CandidateItemPatch {
  itemName?: string | null;
  itemCode?: string | null;
  resultText?: string | null;
  unit?: string | null;
  referenceMin?: number | null;
  referenceMax?: number | null;
  referenceText?: string | null;
  pageNo?: number | null;
  remark?: string | null;
  confirmed?: boolean | null;
}

export interface ImportOutcome {
  jobId: string;
  candidateId: string | null;
  reportId: string | null;
  engine: string;
  status: string;
  itemCount: number;
  message: string;
}

export interface ImportJobRow {
  id: string;
  memberId: string;
  memberName: string;
  sourceFilename: string;
  fileType: string;
  status: string;
  progress: number;
  engine: string;
  errorMessage: string | null;
  candidateId: string | null;
  reportId: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface ConfirmOutcome {
  reportId: string;
  resultCount: number;
  abnormalCount: number;
}

export interface ExamCategory {
  id: string;
  name: string;
  /** 上级分类 ID；为空表示大分类（顶层）。 */
  parentId: string | null;
  sortOrder: number;
  itemCount: number;
}

/** 字典导入导出：冲突处理策略。 */
export type DictionaryConflictStrategy = 'skip' | 'overwrite' | 'append';

/** 字典导入预览（只读检查，不写库）。 */
export interface DictionaryImportPreview {
  format: string;
  categoryCount: number;
  itemCount: number;
  /** 文件内部标准名重复的项目（提示用）。 */
  conflicts: string[];
  /** 文件内部名称重复的分类。 */
  categoryConflicts: string[];
}

/** 字典导入结果统计。 */
export interface DictionaryImportResult {
  categoriesAdded: number;
  categoriesUpdated: number;
  itemsAdded: number;
  itemsUpdated: number;
  itemsSkipped: number;
  backupTables: number;
}

/** 新增字典分类输入。 */
export interface ExamCategoryInput {
  name: string;
  parentId?: string | null;
  sortOrder?: number | null;
}

/** 编辑字典分类输入（提交完整表单；parentId = null 表示移到顶层）。 */
export interface ExamCategoryUpdate {
  name: string;
  parentId?: string | null;
  sortOrder?: number | null;
}

export interface ExamItem {
  id: string;
  categoryId: string;
  categoryName: string;
  standardName: string;
  englishName: string | null;
  abbreviation: string | null;
  aliases: string[];
  defaultUnit: string | null;
  /** 字典默认参考范围原文（如 "9-50"、"阴性(-)"）。 */
  defaultReferenceText: string | null;
  defaultReferenceMin: number | null;
  defaultReferenceMax: number | null;
  resultType: string;
  description: string | null;
  sortOrder: number;
}

/** 新增字典项目输入。 */
export interface ExamItemInput {
  categoryId: string;
  standardName: string;
  englishName?: string | null;
  abbreviation?: string | null;
  aliases?: string[];
  defaultUnit?: string | null;
  defaultReferenceText?: string | null;
  defaultReferenceMin?: number | null;
  defaultReferenceMax?: number | null;
  resultType?: string | null;
  description?: string | null;
  sortOrder?: number | null;
}

/** 编辑字典项目输入：undefined = 不修改；文本传空字符串 = 清空；aliases 传数组整体替换。 */
export interface ExamItemPatch {
  categoryId?: string;
  standardName?: string;
  englishName?: string | null;
  abbreviation?: string | null;
  aliases?: string[] | null;
  defaultUnit?: string | null;
  defaultReferenceText?: string | null;
  defaultReferenceMin?: number | null;
  defaultReferenceMax?: number | null;
  resultType?: string;
  description?: string | null;
  sortOrder?: number | null;
}

export interface MonthPoint {
  month: string;
  count: number;
}

export interface TrendPoint {
  date: string;
  value: number;
  resultText: string;
  unit: string | null;
  referenceMin: number | null;
  referenceMax: number | null;
  abnormalStatus: AbnormalStatus;
  reportId: string;
  reportName: string;
  hospitalName: string | null;
}

export interface IndicatorOption {
  itemId: string;
  itemName: string;
  abbreviation: string | null;
  categoryName: string | null;
  units: string[];
  pointCount: number;
  lastDate: string | null;
}

export interface TrendSeries {
  itemId: string;
  itemName: string;
  unit: string;
  availableUnits: string[];
  points: TrendPoint[];
  mixedUnitNote: string | null;
}

export interface AbnormalRow {
  id: string;
  memberId: string;
  memberName: string;
  reportId: string;
  reportName: string;
  hospitalName: string | null;
  itemId: string | null;
  itemName: string;
  resultText: string;
  unit: string | null;
  referenceText: string | null;
  abnormalStatus: AbnormalStatus;
  testDate: string | null;
}

export interface AbnormalityDetail {
  row: AbnormalRow;
  history: TrendPoint[];
}

export interface StatsOverview {
  scopeLabel: string;
  totalReports: number;
  totalItems: number;
  totalAbnormal: number;
  yearly: NameCount[];
  monthly: MonthPoint[];
  byType: NameCount[];
  byCategory: NameCount[];
  byHospital: NameCount[];
  abnormalRanking: NameCount[];
}

export interface ArchiveEntry {
  date: string;
  kind: string;
  title: string;
  subtitle: string;
  reportId: string | null;
  abnormalCount: number;
}

export interface ArchiveView {
  member: FamilyMember;
  reportCount: number;
  abnormalCount: number;
  normalCount: number;
  timeline: ArchiveEntry[];
  abnormalTop: NameCount[];
}

export interface BackupRecord {
  id: string;
  fileName: string;
  filePath: string;
  size: number;
  sha256: string;
  includesFiles: boolean;
  reportCount: number;
  fileCount: number;
  status: string;
  createdAt: number;
}

export interface DeleteBackupOutcome {
  fileMissing: boolean;
  fileName: string;
}

export interface BackupStatus {
  backupDir: string;
  count: number;
  totalSize: number;
  lastBackupAt: string | null;
  lastBackupPath: string | null;
}

export interface BackupVerifyResult {
  valid: boolean;
  fileName: string;
  size: number;
  createdAt: string | null;
  reportCount: number;
  fileCount: number;
  databaseReadable: boolean;
  message: string;
}

export interface RestoreOutcome {
  reportCount: number;
  fileCount: number;
  safetyCopy: string;
  message: string;
}

export interface HealthReminder {
  id: string;
  memberId: string | null;
  title: string;
  remindDate: string | null;
  content: string | null;
  status: string;
  createdAt: number;
}

export interface ReminderInput {
  memberId?: string | null;
  title: string;
  remindDate?: string | null;
  content?: string | null;
}

export interface DashboardSummary {
  scopeLabel: string;
  memberCount: number;
  reportCount: number;
  monthReportCount: number;
  normalReportCount: number;
  abnormalReportCount: number;
  abnormalItemCount: number;
  pendingReviewCount: number;
  monthlyTrend: MonthPoint[];
  typeDistribution: NameCount[];
  recentReports: MedicalReport[];
  abnormalAlerts: AbnormalRow[];
  reminders: HealthReminder[];
  backup: BackupStatus;
}

export type UiThemeMode = 'light' | 'dark' | 'system';
export type AutoBackupMode = 'off' | 'on_exit' | 'weekly' | 'monthly';
export type CloseBehavior = 'exit' | 'minimize_to_tray';

export interface AppSettings {
  autoLockMinutes: number;
  uiFontScale: number;
  uiTheme: UiThemeMode;
  backupDir: string;
  autoBackupMode: AutoBackupMode;
  autoBackupKeep: number;
  autoBackupIncludeFiles: boolean;
  closeBehavior: CloseBehavior;
  dataDir: string;
  appVersion: string;
  cipherVersion: string | null;
  schemaVersion: number;
  kdfLabel: string;
  encryptionLabel: string;
  offlineGuarantee: boolean;
}

export interface PasswordChangeInput {
  currentPassword: string;
  newPassword: string;
}

export interface PasswordChangeOutcome {
  fileCount: number;
  message: string;
}

export interface SettingsPatch {
  autoLockMinutes?: number | null;
  uiFontScale?: number | null;
  uiTheme?: UiThemeMode | null;
  backupDir?: string | null;
  autoBackupMode?: AutoBackupMode | null;
  autoBackupKeep?: number | null;
  autoBackupIncludeFiles?: boolean | null;
  closeBehavior?: CloseBehavior | null;
}
