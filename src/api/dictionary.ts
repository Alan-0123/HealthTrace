import { call } from './invoke';
import type {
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
