import { computed, ref } from 'vue';
import { defineStore } from 'pinia';
import {
  createExamCategory as apiCreateCategory,
  createExamItem as apiCreateItem,
  deleteExamCategory as apiDeleteCategory,
  deleteExamItem as apiDeleteItem,
  getExamCategories,
  getExamItems,
  updateExamCategory as apiUpdateCategory,
  updateExamItem as apiUpdateItem,
} from '@/api/dictionary';
import type {
  ExamCategory,
  ExamCategoryInput,
  ExamCategoryUpdate,
  ExamItem,
  ExamItemInput,
  ExamItemPatch,
} from '@/types';

/** 数据超过该时长即视为过期，回到页面/窗口聚焦时自动重取。 */
const FRESH_MS = 3000;

/**
 * 检查字典的共享数据源。
 *
 * 复核页与字典管理页消费同一份响应式数据：任一页面新增/编辑/删除字典项后，
 * 其他页面无需重新进入即可看到最新内容；`version` 递增用于触发依赖方刷新。
 */
export const useDictionaryStore = defineStore('dictionary', () => {
  const items = ref<ExamItem[]>([]);
  const categories = ref<ExamCategory[]>([]);
  const loading = ref(false);
  const loadedAt = ref(0);
  /** 字典内容真正变化时递增（仅凭时间戳或重复加载不递增），供页面判断是否需要重匹配。 */
  const version = ref(0);
  let signature = '';

  const itemCount = computed(() => items.value.length);

  function isFresh(): boolean {
    return loadedAt.value > 0 && Date.now() - loadedAt.value < FRESH_MS;
  }

  function fingerprint(list: ExamItem[], cats: ExamCategory[]): string {
    return JSON.stringify([
      cats.map((c) => [c.id, c.name, c.parentId, c.sortOrder]),
      list.map((i) => [
        i.id,
        i.categoryId,
        i.standardName,
        i.abbreviation,
        i.aliases,
        i.defaultUnit,
        i.defaultReferenceText,
        i.defaultReferenceMin,
        i.defaultReferenceMax,
        i.resultType,
        i.sortOrder,
      ]),
    ]);
  }

  /** 拉取字典；未过期且非强制时跳过，避免频繁 IPC。 */
  async function load(force = false): Promise<void> {
    if (!force && isFresh() && items.value.length > 0) return;
    loading.value = true;
    try {
      const [cats, list] = await Promise.all([getExamCategories(), getExamItems(null)]);
      categories.value = cats;
      items.value = list;
      loadedAt.value = Date.now();
      const next = fingerprint(list, cats);
      if (next !== signature) {
        signature = next;
        version.value += 1;
      }
    } finally {
      loading.value = false;
    }
  }

  function invalidate(): void {
    loadedAt.value = 0;
  }

  function byId(itemId: string): ExamItem | undefined {
    return items.value.find((item) => item.id === itemId);
  }

  function itemsOf(categoryId: string): ExamItem[] {
    if (!categoryId) return items.value;
    return items.value.filter((item) => item.categoryId === categoryId);
  }

  /* ------------------------------ 写操作（写完即重载） ------------------------------ */

  async function createItem(input: ExamItemInput): Promise<ExamItem> {
    const created = await apiCreateItem(input);
    await load(true);
    return created;
  }

  async function updateItem(itemId: string, patch: ExamItemPatch): Promise<ExamItem> {
    const updated = await apiUpdateItem(itemId, patch);
    await load(true);
    return updated;
  }

  async function removeItem(itemId: string): Promise<void> {
    await apiDeleteItem(itemId);
    await load(true);
  }

  async function createCategory(input: ExamCategoryInput): Promise<ExamCategory> {
    const created = await apiCreateCategory(input);
    await load(true);
    return created;
  }

  async function updateCategory(categoryId: string, data: ExamCategoryUpdate): Promise<ExamCategory> {
    const updated = await apiUpdateCategory(categoryId, data);
    await load(true);
    return updated;
  }

  async function removeCategory(categoryId: string): Promise<void> {
    await apiDeleteCategory(categoryId);
    await load(true);
  }

  return {
    items,
    categories,
    loading,
    version,
    itemCount,
    load,
    invalidate,
    byId,
    itemsOf,
    createItem,
    updateItem,
    removeItem,
    createCategory,
    updateCategory,
    removeCategory,
  };
});
