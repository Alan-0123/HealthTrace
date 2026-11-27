import { call } from './invoke';
import type {
  DictionaryConflictStrategy,
  DictionaryImportPreview,
  DictionaryImportResult,
  ExamCategory,
  ExamCategoryInput,
  ExamCategoryUpdate,
  ExamItem,
  ExamItemInput,
  ExamItemPatch,
} from '@/types';

export function getExamCategories(): Promise<ExamCategory[]> {
  return call<ExamCategory[]>('get_exam_categories');
}

export function getExamItems(categoryId?: string | null): Promise<ExamItem[]> {
  return call<ExamItem[]>('get_exam_items', { categoryId: categoryId ?? null });
}

export function createExamItem(data: ExamItemInput): Promise<ExamItem> {
  return call<ExamItem>('create_exam_item', { data });
}

export function updateExamItem(itemId: string, data: ExamItemPatch): Promise<ExamItem> {
  return call<ExamItem>('update_exam_item', { itemId, data });
}

export function deleteExamItem(itemId: string): Promise<void> {
  return call<void>('delete_exam_item', { itemId });
}

export function createExamCategory(data: ExamCategoryInput): Promise<ExamCategory> {
  return call<ExamCategory>('create_exam_category', { data });
}

export function updateExamCategory(categoryId: string, data: ExamCategoryUpdate): Promise<ExamCategory> {
  return call<ExamCategory>('update_exam_category', { categoryId, data });
}

export function deleteExamCategory(categoryId: string): Promise<void> {
  return call<void>('delete_exam_category', { categoryId });
}

/** 导出字典到用户选择的文件，返回导出的项目数。 */
export function exportDictionary(target: string, format: 'json' | 'csv'): Promise<number> {
  return call<number>('export_dictionary', { target, format });
}

/** 预览字典导入文件（不写库）。 */
export function previewDictionaryImport(path: string): Promise<DictionaryImportPreview> {
  return call<DictionaryImportPreview>('preview_dictionary_import', { path });
}

/** 导入字典（事务内合并，失败自动回滚）。 */
export function importDictionary(
  path: string,
  strategy: DictionaryConflictStrategy,
): Promise<DictionaryImportResult> {
  return call<DictionaryImportResult>('import_dictionary', { path, strategy });
}
