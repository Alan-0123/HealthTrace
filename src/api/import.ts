import { call } from './invoke';
import type { ImportJobRow, ImportOutcome, ReportType } from '@/types';

/** 导入报告：检查类型由用户选择；Rust 侧在阻塞线程池执行解析与 OCR，不阻塞界面。 */
export function importMedicalReport(
  memberId: string,
  filePaths: string[],
  reportType: ReportType,
): Promise<ImportOutcome[]> {
  return call<ImportOutcome[]>('import_medical_report', { memberId, filePaths, reportType });
}

export function getImportJobs(memberId?: string | null): Promise<ImportJobRow[]> {
  return call<ImportJobRow[]>('get_import_jobs', { memberId: memberId ?? null });
}

/** 删除导入任务；未确认的候选数据与加密原始文件一并删除。 */
export function deleteImportJob(jobId: string): Promise<void> {
  return call<void>('delete_import_job', { jobId });
}

export function getOcrAvailability(): Promise<boolean> {
  return call<boolean>('get_ocr_availability');
}
