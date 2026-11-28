import { call } from './invoke';
import type {
  ExamDetailExportQuery,
  ExamExportPayload,
  ExamResultRow,
  MedicalReport,
  PageResult,
  ReportDetail,
  ReportFilePayload,
  ReportFilterOptions,
  ReportQuery,
  ReportUpdateInput,
} from '@/types';

export function getReportList(query: ReportQuery): Promise<PageResult<MedicalReport>> {
  return call<PageResult<MedicalReport>>('get_report_list', { query });
}

export function getReportDetail(reportId: string): Promise<ReportDetail> {
  return call<ReportDetail>('get_report_detail', { reportId });
}

export function updateReport(
  reportId: string,
  data: ReportUpdateInput,
): Promise<MedicalReport> {
  return call<MedicalReport>('update_report', { reportId, data });
}

/** 设置报告所属子分类；传 null 表示清空分类。 */
export function setReportCategory(reportId: string, categoryId: string | null): Promise<MedicalReport> {
  return call<MedicalReport>('set_report_category', { reportId, categoryId });
}

export function deleteReport(reportId: string): Promise<void> {
  return call<void>('delete_report', { reportId });
}

/** 受控解密：明文只在内存中用于即时预览。 */
export function getReportFile(reportId: string): Promise<ReportFilePayload> {
  return call<ReportFilePayload>('get_report_file', { reportId });
}

export function getReportFilterOptions(memberId?: string | null): Promise<ReportFilterOptions> {
  return call<ReportFilterOptions>('get_report_filter_options', { memberId: memberId ?? null });
}

/** 导出 CSV；返回写入的数据行数，target 为用户通过保存对话框选定的路径。 */
export function exportExamDetails(query: ExamDetailExportQuery, target: string): Promise<number> {
  return call<number>('export_exam_details', { query, target });
}

/** 获取统一导出网格，供 PDF / PNG / JPG 在前端渲染。 */
export function getExamExportPayload(query: ExamDetailExportQuery): Promise<ExamExportPayload> {
  return call<ExamExportPayload>('get_exam_export_payload', { query });
}

/** 保存前端生成的导出文件（base64）；后端禁止写入数据目录。 */
export function writeExportFile(target: string, dataBase64: string): Promise<void> {
  return call<void>('write_export_file', { target, dataBase64 });
}

export type { ExamResultRow };
