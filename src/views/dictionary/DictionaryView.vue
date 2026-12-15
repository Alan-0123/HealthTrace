<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { ElMessageBox } from "element-plus";
import { open, save } from "@tauri-apps/plugin-dialog";
import PanelCard from "@/components/PanelCard.vue";
import SvgIcon from "@/components/SvgIcon.vue";
import { useDictionaryStore } from "@/stores/dictionary";
import {
  exportDictionary,
  importDictionary,
  previewDictionaryImport,
} from "@/api/dictionary";
import { notifyError, notifySuccess } from "@/utils/feedback";
import type {
  DictionaryConflictStrategy,
  DictionaryImportPreview,
  ExamCategory,
  ExamItem,
} from "@/types";

/** 与复核页共用同一份字典数据：这里的增删改会立刻反映到复核页。 */
const dictStore = useDictionaryStore();
const categories = computed(() => dictStore.categories);
const items = computed(() => dictStore.items);
const loading = computed(() => dictStore.loading);
const selectedCategoryId = ref<string>("");
const keyword = ref("");

/* ------------------------------ 项目表单 ------------------------------ */

const dialogVisible = ref(false);
const editingId = ref<string>("");
const saving = ref(false);

const form = reactive({
  categoryId: "",
  standardName: "",
  englishName: "",
  abbreviation: "",
  aliases: "",
  defaultUnit: "",
  defaultReferenceText: "",
  defaultReferenceMin: null as number | null,
  defaultReferenceMax: null as number | null,
  resultType: "numeric",
  description: "",
  sortOrder: 0,
});

/* ------------------------------ 分类表单 ------------------------------ */

type CategoryDialogMode = "create-big" | "create-sub" | "edit";
const categoryDialogVisible = ref(false);
const categoryDialogMode = ref<CategoryDialogMode>("create-big");
const categoryEditingId = ref("");
const categoryForm = reactive({
  name: "",
  parentId: "",
  sortOrder: 0,
});

type CategoryNode = ExamCategory & { children: ExamCategory[] };

/** 大分类 + 子分类的两级树。 */
const categoryTree = computed<CategoryNode[]>(() => {
  const roots = categories.value
    .filter((c) => !c.parentId)
    .map((c) => ({ ...c, children: [] as ExamCategory[] }));
  const byId = new Map(roots.map((c) => [c.id, c]));
  for (const cat of categories.value) {
    if (!cat.parentId) continue;
    const parent = byId.get(cat.parentId);
    if (parent) parent.children.push(cat);
    else roots.push({ ...cat, children: [] });
  }
  for (const node of roots)
    node.children.sort((a, b) => a.sortOrder - b.sortOrder);
  return roots.sort((a, b) => a.sortOrder - b.sortOrder);
});

/**
 * 当前筛选生效的分类 ID 集合。
 *
 * - 未选分类（`''`）→ `null`，表示不过滤（全部项目）；
 * - 选中子分类 → 仅该子分类；
 * - 选中大分类 → 该大类**自身 + 全部子分类**。
 *
 * 之所以包含大类自身：部分项目直接挂在大类下而不属于任何子分类，
 * 若只按子分类过滤会漏掉它们（表现为「点大类看到空列表」）。
 */
const activeCategoryIds = computed<string[] | null>(() => {
  const id = selectedCategoryId.value;
  if (!id) return null;
  const node = categoryTree.value.find((c) => c.id === id);
  if (!node) return [id];
  return [node.id, ...node.children.map((c) => c.id)];
});

const filteredItems = computed(() => {
  const kw = keyword.value.trim().toLowerCase();
  const scope = activeCategoryIds.value;
  return items.value
    .filter((i) => !scope || scope.includes(i.categoryId))
    .filter((i) => {
      if (!kw) return true;
      return (
        i.standardName.toLowerCase().includes(kw) ||
        (i.abbreviation ?? "").toLowerCase().includes(kw) ||
        i.aliases.some((a) => a.toLowerCase().includes(kw))
      );
    });
});

/* ------------------------------ 项目列表排序 ------------------------------ */

type ItemSortColumn =
  | "sortOrder"
  | "standardName"
  | "abbreviation"
  | "aliases"
  | "defaultUnit"
  | "reference"
  | "resultType"
  | "categoryName";
type ItemSortOrder = "ascending" | "descending" | null;

const sortColumn = ref<ItemSortColumn>("sortOrder");
const sortOrder = ref<ItemSortOrder>("ascending");
const zhCollator = new Intl.Collator("zh-CN", {
  numeric: true,
  sensitivity: "base",
});

function sortableText(value: string | null | undefined): string {
  return (value ?? "").trim().toLowerCase();
}

function itemSortValue(item: ExamItem, column: ItemSortColumn): string {
  switch (column) {
    case "sortOrder":
      return String(item.sortOrder);
    case "standardName":
      return sortableText(item.standardName);
    case "abbreviation":
      return sortableText(item.abbreviation);
    case "aliases":
      return sortableText(item.aliases.join("，"));
    case "defaultUnit":
      return sortableText(item.defaultUnit);
    case "reference":
      return sortableText(
        item.defaultReferenceText ??
          (item.defaultReferenceMin !== null ||
          item.defaultReferenceMax !== null
            ? `${item.defaultReferenceMin ?? ""}-${item.defaultReferenceMax ?? ""}`
            : ""),
      );
    case "resultType":
      return sortableText(item.resultType);
    case "categoryName":
      return sortableText(item.categoryName);
  }
}

const sortedItems = computed(() => {
  const order = sortOrder.value;
  if (!order) return filteredItems.value;
  const direction = order === "ascending" ? 1 : -1;
  const column = sortColumn.value;
  return [...filteredItems.value].sort((a, b) => {
    if (column === "sortOrder") {
      const cmp = a.sortOrder - b.sortOrder;
      return cmp === 0 ? 0 : cmp * direction;
    }
    const cmp = zhCollator.compare(
      itemSortValue(a, column),
      itemSortValue(b, column),
    );
    return cmp === 0 ? 0 : cmp * direction;
  });
});

function onItemSortChange({
  prop,
  order,
}: {
  prop: string;
  order: ItemSortOrder;
}): void {
  sortColumn.value = (prop || "sortOrder") as ItemSortColumn;
  sortOrder.value = order;
}

const editingCategoryName = computed(
  () =>
    categories.value.find((c) => c.id === selectedCategoryId.value)?.name ?? "",
);

/* ------------------------------ 字典导入 / 导出 ------------------------------ */

const exportVisible = ref(false);
const exportFormat = ref<"json" | "csv">("json");
const exporting = ref(false);

const importVisible = ref(false);
const importPath = ref("");
const importFileName = ref("");
const importPreview = ref<DictionaryImportPreview | null>(null);
const importStrategy = ref<DictionaryConflictStrategy>("skip");
const importing = ref(false);

async function openExport(): Promise<void> {
  exportFormat.value = "json";
  exportVisible.value = true;
}

async function doExport(): Promise<void> {
  exporting.value = true;
  try {
    const target = await save({
      title: "导出检查字典",
      defaultPath: `HealthTrace-字典-${new Date().toISOString().slice(0, 10)}.${exportFormat.value}`,
      filters: [
        exportFormat.value === "json"
          ? { name: "JSON 文件", extensions: ["json"] }
          : { name: "CSV 文件", extensions: ["csv"] },
      ],
    });
    if (!target) return;
    const count = await exportDictionary(target, exportFormat.value);
    notifySuccess(`字典已导出，共 ${count} 个项目。`);
    exportVisible.value = false;
  } catch (err) {
    notifyError(err);
  } finally {
    exporting.value = false;
  }
}

async function openImport(): Promise<void> {
  importPath.value = "";
  importFileName.value = "";
  importPreview.value = null;
  importStrategy.value = "skip";
  importVisible.value = true;
}

async function chooseImportFile(): Promise<void> {
  try {
    const selected = await open({
      title: "选择字典文件",
      multiple: false,
      filters: [{ name: "字典文件", extensions: ["json", "csv"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    importPath.value = selected;
    importFileName.value = selected.split(/[\\/]/).pop() ?? selected;
    importPreview.value = await previewDictionaryImport(selected);
  } catch (err) {
    importPreview.value = null;
    notifyError(err);
  }
}

async function doImport(): Promise<void> {
  if (!importPath.value) return;
  importing.value = true;
  try {
    const result = await importDictionary(
      importPath.value,
      importStrategy.value,
    );
    notifySuccess(
      `导入完成：新增分类 ${result.categoriesAdded}、更新分类 ${result.categoriesUpdated}、` +
        `新增项目 ${result.itemsAdded}、更新项目 ${result.itemsUpdated}（跳过 ${result.itemsSkipped}）。`,
    );
    await dictStore.load(true);
    importVisible.value = false;
  } catch (err) {
    notifyError(err);
  } finally {
    importing.value = false;
  }
}

/* ------------------------------ 分类手风琴 ------------------------------ */

/** 当前展开的大分类 ID；空表示全部收起。单开模式：展开一个会收起其他。 */
const expandedCategoryId = ref<string>("");

/** 首次拿到分类数据时默认展开第一个含子分类的大分类（仅初始化一次）。 */
let accordionInitialized = false;
watch(categoryTree, (tree) => {
  if (accordionInitialized || !tree.length || expandedCategoryId.value) return;
  const first = tree.find((c) => c.children.length > 0);
  if (first) {
    expandedCategoryId.value = first.id;
    accordionInitialized = true;
  }
});

function toggleCategory(node: CategoryNode): void {
  // 点击大分类：手风琴展开/收起，同时把列表范围切到该大类及其全部子分类。
  // 与旧行为（只按大类 id 精确过滤 → 因项目都挂在子类下而必然为空）不同，
  // 现在由 activeCategoryIds 展开为「大类 + 子类」，右侧始终有内容。
  expandedCategoryId.value =
    expandedCategoryId.value === node.id ? "" : node.id;
  selectedCategoryId.value = node.id;
}

function onSubCategoryClick(node: CategoryNode, subId: string): void {
  // 选中子分类时确保其父级处于展开状态（若父级被收起）。
  if (expandedCategoryId.value !== node.id) expandedCategoryId.value = node.id;
  selectedCategoryId.value = subId;
}

async function load(): Promise<void> {
  try {
    await dictStore.load(true);
    if (
      selectedCategoryId.value &&
      !categories.value.some((c) => c.id === selectedCategoryId.value)
    ) {
      selectedCategoryId.value = "";
    }
  } catch (err) {
    notifyError(err);
  }
}

function categoryCount(categoryId: string): number {
  if (!categoryId) return items.value.length;
  return items.value.filter((i) => i.categoryId === categoryId).length;
}

/* ------------------------------ 项目新增 / 编辑 / 删除 ------------------------------ */

function openCreate(): void {
  editingId.value = "";
  Object.assign(form, {
    categoryId:
      selectedCategoryId.value ||
      categoryTree.value.find((c) => c.children.length > 0)?.children[0]?.id ||
      categoryTree.value.find((c) => c.children.length === 0)?.id ||
      "",
    standardName: "",
    englishName: "",
    abbreviation: "",
    aliases: "",
    defaultUnit: "",
    defaultReferenceText: "",
    defaultReferenceMin: null,
    defaultReferenceMax: null,
    resultType: "numeric",
    description: "",
    sortOrder: 0,
  });
  dialogVisible.value = true;
}

function openEdit(item: ExamItem): void {
  editingId.value = item.id;
  Object.assign(form, {
    categoryId: item.categoryId,
    standardName: item.standardName,
    englishName: item.englishName ?? "",
    abbreviation: item.abbreviation ?? "",
    aliases: item.aliases.join("，"),
    defaultUnit: item.defaultUnit ?? "",
    defaultReferenceText: item.defaultReferenceText ?? "",
    defaultReferenceMin: item.defaultReferenceMin,
    defaultReferenceMax: item.defaultReferenceMax,
    resultType: item.resultType,
    description: item.description ?? "",
    sortOrder: item.sortOrder,
  });
  dialogVisible.value = true;
}

async function submitDialog(): Promise<void> {
  if (!form.standardName.trim()) {
    notifyError(new Error("标准项目名称不能为空。"));
    return;
  }
  if (!form.categoryId) {
    notifyError(new Error("请选择所属分类。"));
    return;
  }
  saving.value = true;
  try {
    const aliases = form.aliases
      .split(/[，,]/)
      .map((s) => s.trim())
      .filter(Boolean);
    const reference = {
      defaultReferenceText: form.defaultReferenceText.trim() || null,
      defaultReferenceMin: form.defaultReferenceMin,
      defaultReferenceMax: form.defaultReferenceMax,
    };
    if (editingId.value) {
      await dictStore.updateItem(editingId.value, {
        categoryId: form.categoryId,
        standardName: form.standardName.trim(),
        englishName: form.englishName.trim(),
        abbreviation: form.abbreviation.trim(),
        aliases,
        defaultUnit: form.defaultUnit.trim(),
        ...reference,
        resultType: form.resultType,
        description: form.description.trim(),
        sortOrder: form.sortOrder,
      });
      notifySuccess("字典项目已更新，复核页与已确认结果将同步最新定义。");
    } else {
      await dictStore.createItem({
        categoryId: form.categoryId,
        standardName: form.standardName.trim(),
        englishName: form.englishName.trim() || null,
        abbreviation: form.abbreviation.trim() || null,
        aliases,
        defaultUnit: form.defaultUnit.trim() || null,
        ...reference,
        resultType: form.resultType,
        description: form.description.trim() || null,
        sortOrder: form.sortOrder,
      });
      notifySuccess("字典项目已新增，导入识别与复核补充均可使用。");
    }
    dialogVisible.value = false;
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

async function removeItem(item: ExamItem): Promise<void> {
  try {
    await ElMessageBox.confirm(
      `确认删除字典项目「${item.standardName}」？若已有正式检测结果引用，将被拒绝删除。`,
      "删除字典项目",
      { confirmButtonText: "删除", cancelButtonText: "取消", type: "warning" },
    );
  } catch {
    return;
  }
  try {
    await dictStore.removeItem(item.id);
    notifySuccess("字典项目已删除，复核页同步生效。");
  } catch (err) {
    notifyError(err);
  }
}

/* ------------------------------ 分类层级维护 ------------------------------ */

const categoryDialogTitle = computed(() => {
  switch (categoryDialogMode.value) {
    case "create-big":
      return "新增大分类";
    case "create-sub":
      return "新增子分类";
    default:
      return "编辑分类";
  }
});

function openCreateBigCategory(): void {
  categoryDialogMode.value = "create-big";
  categoryEditingId.value = "";
  Object.assign(categoryForm, {
    name: "",
    parentId: "",
    sortOrder: categories.value.length * 10 + 10,
  });
  categoryDialogVisible.value = true;
}

function openCreateSubCategory(parent: CategoryNode): void {
  categoryDialogMode.value = "create-sub";
  categoryEditingId.value = "";
  Object.assign(categoryForm, {
    name: "",
    parentId: parent.id,
    sortOrder: parent.children.length * 10 + 10,
  });
  categoryDialogVisible.value = true;
}

function openEditCategory(category: ExamCategory): void {
  categoryDialogMode.value = "edit";
  categoryEditingId.value = category.id;
  Object.assign(categoryForm, {
    name: category.name,
    parentId: category.parentId ?? "",
    sortOrder: category.sortOrder,
  });
  categoryDialogVisible.value = true;
}

async function submitCategoryDialog(): Promise<void> {
  const name = categoryForm.name.trim();
  if (!name) {
    notifyError(new Error("分类名称不能为空。"));
    return;
  }
  saving.value = true;
  try {
    const payload = {
      name,
      parentId: categoryForm.parentId.trim() || null,
      sortOrder: categoryForm.sortOrder,
    };
    if (categoryDialogMode.value === "edit") {
      await dictStore.updateCategory(categoryEditingId.value, payload);
      notifySuccess("分类已更新。");
    } else {
      await dictStore.createCategory(payload);
      notifySuccess(
        categoryDialogMode.value === "create-big"
          ? "大分类已新增。"
          : "子分类已新增。",
      );
    }
    categoryDialogVisible.value = false;
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

async function removeCategory(
  category: ExamCategory & { children?: ExamCategory[] },
): Promise<void> {
  const used = categoryCount(category.id);
  if (used > 0) {
    notifyError(
      new Error(`「${category.name}」下还有 ${used} 个项目，请先删除或转移。`),
    );
    return;
  }
  const childCount = category.children?.length ?? 0;
  if (childCount > 0) {
    notifyError(
      new Error(
        `「${category.name}」下还有 ${childCount} 个子分类，请先删除或转移。`,
      ),
    );
    return;
  }
  try {
    await ElMessageBox.confirm(
      `确认删除分类「${category.name}」？`,
      "删除分类",
      {
        confirmButtonText: "删除",
        cancelButtonText: "取消",
        type: "warning",
      },
    );
  } catch {
    return;
  }
  try {
    await dictStore.removeCategory(category.id);
    if (selectedCategoryId.value === category.id) selectedCategoryId.value = "";
    notifySuccess("分类已删除。");
  } catch (err) {
    notifyError(err);
  }
}

function resultTypeLabel(value: string): string {
  return value === "qualitative" ? "定性" : "数值";
}

function referenceLabel(item: ExamItem): string {
  if (item.defaultReferenceText) return item.defaultReferenceText;
  if (item.defaultReferenceMin !== null && item.defaultReferenceMax !== null) {
    return `${item.defaultReferenceMin} - ${item.defaultReferenceMax}`;
  }
  return "—";
}

onMounted(load);
</script>

<template>
  <div class="ht-page dict-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">检查字典</h1>
        <p class="ht-page-desc">
          检测项目的标准名、别名、单位与参考范围对照表；导入识别、补充项目、趋势统计均以此为准。
        </p>
      </div>
      <el-button type="primary" @click="openCreate">
        <SvgIcon name="plus" :size="14" style="margin-right: 4px" />新增项目
      </el-button>
    </div>

    <div class="dict-body">
      <PanelCard title="分类" class="category-card">
        <template #extra>
          <div class="cat-toolbar">
            <el-button link type="primary" size="small" @click="openExport"
              >导出</el-button
            >
            <el-button link type="primary" size="small" @click="openImport"
              >导入</el-button
            >
            <el-icon
              class="cat-add"
              title="新增大分类"
              @click="openCreateBigCategory"
            >
              <SvgIcon name="plus" :size="14" />
            </el-icon>
          </div>
        </template>
        <div
          class="category-row"
          :class="{ active: selectedCategoryId === '' }"
          @click="selectedCategoryId = ''"
        >
          <span>全部项目</span>
          <span class="count">{{ categoryCount("") }}</span>
        </div>
        <div v-for="node in categoryTree" :key="node.id" class="category-group">
          <div
            class="category-row group-row"
            :class="{
              active: selectedCategoryId === node.id,
              expanded: expandedCategoryId === node.id,
            }"
            role="button"
            :aria-expanded="expandedCategoryId === node.id"
            :title="expandedCategoryId === node.id ? '点击收起' : '点击展开'"
            @click="toggleCategory(node)"
          >
            <el-icon
              class="chevron"
              :class="{ 'is-open': expandedCategoryId === node.id }"
            >
              <SvgIcon name="chevron-down" :size="14" />
            </el-icon>
            <span class="cat-name group-name">{{ node.name }}</span>
            <span class="cat-actions">
              <el-icon
                class="cat-btn"
                title="新增子分类"
                @click.stop="openCreateSubCategory(node)"
              >
                <SvgIcon name="plus" :size="13" />
              </el-icon>
              <el-icon
                class="cat-btn"
                title="编辑"
                @click.stop="openEditCategory(node)"
              >
                <SvgIcon name="edit" :size="13" />
              </el-icon>
              <el-icon
                class="cat-btn"
                :class="{
                  disabled:
                    node.children.length > 0 || categoryCount(node.id) > 0,
                }"
                title="删除（仅空分类）"
                @click.stop="removeCategory(node)"
              >
                <SvgIcon name="trash" :size="13" />
              </el-icon>
            </span>
          </div>
          <div
            class="accordion-panel"
            :class="{ 'is-open': expandedCategoryId === node.id }"
          >
            <div class="accordion-panel-inner">
              <div
                v-for="sub in node.children"
                :key="sub.id"
                class="category-row sub-row"
                :class="{ active: selectedCategoryId === sub.id }"
                @click="onSubCategoryClick(node, sub.id)"
              >
                <span class="cat-name">{{ sub.name }}</span>
                <span class="cat-actions">
                  <span class="count">{{ categoryCount(sub.id) }}</span>
                  <el-icon
                    class="cat-btn"
                    title="编辑"
                    @click.stop="openEditCategory(sub)"
                  >
                    <SvgIcon name="edit" :size="13" />
                  </el-icon>
                  <el-icon
                    class="cat-btn"
                    :class="{ disabled: categoryCount(sub.id) > 0 }"
                    title="删除（仅空分类）"
                    @click.stop="removeCategory(sub)"
                  >
                    <SvgIcon name="trash" :size="13" />
                  </el-icon>
                </span>
              </div>
              <div v-if="!node.children.length" class="accordion-empty">
                暂无子分类
              </div>
            </div>
          </div>
        </div>
      </PanelCard>

      <PanelCard
        :title="selectedCategoryId ? editingCategoryName : '全部项目'"
        class="items-card"
      >
        <div class="toolbar">
          <el-input
            v-model="keyword"
            placeholder="搜索标准名 / 缩写 / 别名"
            clearable
            style="width: 260px"
          >
            <template #prefix><SvgIcon name="search" :size="14" /></template>
          </el-input>
          <span class="hint"
            >共 {{ filteredItems.length }} 个项目 · 点击列名排序</span
          >
        </div>

        <el-table
          :data="sortedItems"
          size="small"
          v-loading="loading"
          max-height="560"
          :default-sort="{ prop: sortColumn, order: sortOrder }"
          @sort-change="onItemSortChange"
        >
          <el-table-column
            prop="sortOrder"
            label="排序"
            width="72"
            sortable="custom"
          >
            <template #default="{ row }">{{ row.sortOrder }}</template>
          </el-table-column>
          <el-table-column
            prop="standardName"
            label="标准名"
            min-width="130"
            show-overflow-tooltip
            sortable="custom"
          />
          <el-table-column
            prop="abbreviation"
            label="缩写"
            width="150"
            show-overflow-tooltip
            sortable="custom"
          />
          <el-table-column
            prop="aliases"
            label="别名"
            min-width="200"
            show-overflow-tooltip
            sortable="custom"
          >
            <template #default="{ row }">
              {{ row.aliases.length ? row.aliases.join("，") : "—" }}
            </template>
          </el-table-column>
          <el-table-column
            prop="defaultUnit"
            label="单位"
            width="100"
            sortable="custom"
          >
            <template #default="{ row }">{{ row.defaultUnit || "—" }}</template>
          </el-table-column>
          <el-table-column
            prop="reference"
            label="参考范围"
            width="150"
            show-overflow-tooltip
            sortable="custom"
          >
            <template #default="{ row }">{{ referenceLabel(row) }}</template>
          </el-table-column>
          <el-table-column
            prop="resultType"
            label="类型"
            width="80"
            sortable="custom"
          >
            <template #default="{ row }">{{
              resultTypeLabel(row.resultType)
            }}</template>
          </el-table-column>
          <el-table-column
            prop="categoryName"
            label="分类"
            show-overflow-tooltip
            width="200"
            sortable="custom"
          />
          <el-table-column label="操作" width="104" fixed="right">
            <template #default="{ row }">
              <el-button link type="primary" size="small" @click="openEdit(row)"
                >编辑</el-button
              >
              <el-button
                link
                type="danger"
                size="small"
                @click="removeItem(row)"
                >删除</el-button
              >
            </template>
          </el-table-column>
          <template #empty>没有匹配的项目</template>
        </el-table>
      </PanelCard>
    </div>

    <el-dialog
      v-model="dialogVisible"
      :title="editingId ? '编辑字典项目' : '新增字典项目'"
      width="560px"
      destroy-on-close
    >
      <el-form label-width="100px">
        <el-form-item label="标准名" required>
          <el-input
            v-model="form.standardName"
            maxlength="40"
            placeholder="如：谷丙转氨酶"
          />
        </el-form-item>
        <el-form-item label="所属分类" required>
          <el-select v-model="form.categoryId" style="width: 100%">
            <el-option-group
              v-for="node in categoryTree"
              :key="node.id"
              :label="node.name"
            >
              <el-option :value="node.id" :label="node.name + '（大分类）'" />
              <el-option
                v-for="sub in node.children"
                :key="sub.id"
                :value="sub.id"
                :label="'　' + sub.name"
              />
            </el-option-group>
          </el-select>
        </el-form-item>
        <el-form-item label="排序值">
          <el-input-number
            v-model="form.sortOrder"
            :min="0"
            :max="999999"
            :step="10"
            style="width: 100%"
          />
        </el-form-item>
        <el-form-item label="英文名">
          <el-input
            v-model="form.englishName"
            maxlength="80"
            placeholder="如：Alanine aminotransferase"
          />
        </el-form-item>
        <el-form-item label="缩写">
          <el-input
            v-model="form.abbreviation"
            maxlength="20"
            placeholder="如：ALT"
          />
        </el-form-item>
        <el-form-item label="别名">
          <el-input
            v-model="form.aliases"
            placeholder="用逗号分隔，如：丙氨酸氨基转移酶,GPT"
          />
        </el-form-item>
        <el-form-item label="默认单位">
          <el-input
            v-model="form.defaultUnit"
            maxlength="20"
            placeholder="如：U/L"
          />
        </el-form-item>
        <el-form-item label="参考范围">
          <el-input
            v-model="form.defaultReferenceText"
            maxlength="60"
            placeholder="如：9-50、阴性(-)"
          />
        </el-form-item>
        <el-form-item label="参考区间">
          <div class="ref-range">
            <el-input-number
              v-model="form.defaultReferenceMin"
              :precision="3"
              :step="0.1"
              placeholder="下限"
              style="width: 100%"
            />
            <span class="ref-dash">-</span>
            <el-input-number
              v-model="form.defaultReferenceMax"
              :precision="3"
              :step="0.1"
              placeholder="上限"
              style="width: 100%"
            />
          </div>
        </el-form-item>
        <el-form-item label="结果类型">
          <el-select v-model="form.resultType" style="width: 100%">
            <el-option label="数值（numeric）" value="numeric" />
            <el-option label="定性（qualitative）" value="qualitative" />
          </el-select>
        </el-form-item>
        <el-form-item label="说明">
          <el-input
            v-model="form.description"
            type="textarea"
            :rows="2"
            maxlength="200"
          />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="saving" @click="submitDialog"
          >保存</el-button
        >
      </template>
    </el-dialog>

    <el-dialog
      v-model="categoryDialogVisible"
      :title="categoryDialogTitle"
      width="420px"
      destroy-on-close
    >
      <el-form label-width="88px">
        <el-form-item label="分类名称" required>
          <el-input v-model="categoryForm.name" maxlength="20" />
        </el-form-item>
        <el-form-item label="上级分类">
          <el-select
            v-model="categoryForm.parentId"
            clearable
            placeholder="不选则为大分类"
            style="width: 100%"
          >
            <el-option
              v-for="node in categoryTree"
              :key="node.id"
              :value="node.id"
              :label="node.name"
              :disabled="
                categoryDialogMode === 'edit' && node.id === categoryEditingId
              "
            />
          </el-select>
        </el-form-item>
        <el-form-item label="排序值">
          <el-input-number
            v-model="categoryForm.sortOrder"
            :min="0"
            :max="9999"
            style="width: 100%"
          />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="categoryDialogVisible = false">取消</el-button>
        <el-button
          type="primary"
          :loading="saving"
          @click="submitCategoryDialog"
          >保存</el-button
        >
      </template>
    </el-dialog>

    <!-- 导出字典 -->
    <el-dialog
      v-model="exportVisible"
      class="export-dialog"
      width="480px"
      :show-header="false"
      destroy-on-close
    >
      <div class="export-shell">
        <div class="export-head">
          <div class="export-head-icon">
            <SvgIcon name="download" :size="16" />
          </div>
          <div class="export-head-copy">
            <div class="export-title">导出检查字典</div>
            <div class="export-subtitle">
              导出完整分类树与字典项目，不含个人隐私数据与报告结果。
            </div>
          </div>
          <button
            type="button"
            class="export-close"
            aria-label="关闭"
            @click="exportVisible = false"
          >
            <SvgIcon name="close" :size="14" />
          </button>
        </div>

        <div class="export-section-label">导出格式</div>
        <div class="export-format-grid" role="radiogroup" aria-label="导出格式">
          <button
            type="button"
            class="export-format-card"
            :class="{ active: exportFormat === 'json' }"
            role="radio"
            :aria-checked="exportFormat === 'json'"
            @click="exportFormat = 'json'"
          >
            <span class="export-format-row">
              <span class="export-radio" />
              <span class="export-format-title">JSON</span>
              <span class="export-badge">推荐</span>
            </span>
            <span class="export-format-desc"
              >保留全部字段<br />适合备份与再导入</span
            >
          </button>
          <button
            type="button"
            class="export-format-card"
            :class="{ active: exportFormat === 'csv' }"
            role="radio"
            :aria-checked="exportFormat === 'csv'"
            @click="exportFormat = 'csv'"
          >
            <span class="export-format-row">
              <span class="export-radio" />
              <span class="export-format-title">CSV</span>
            </span>
            <span class="export-format-desc"
              >可用 Excel 编辑<br />字段会适当简化</span
            >
          </button>
        </div>

        <div class="export-summary">
          <div>
            <div class="export-summary-label">导出内容</div>
            <div class="export-summary-value">完整字典</div>
          </div>
          <div class="export-summary-stats">
            <div class="export-stat">
              <div class="export-stat-value">{{ categories.length }}</div>
              <div class="export-stat-label">个分类</div>
            </div>
            <div class="export-stat-divider" />
            <div class="export-stat">
              <div class="export-stat-value">{{ items.length }}</div>
              <div class="export-stat-label">个项目</div>
            </div>
          </div>
        </div>
      </div>
      <template #footer>
        <div class="export-footer">
          <el-button @click="exportVisible = false">取消</el-button>
          <el-button type="primary" :loading="exporting" @click="doExport"
            >选择位置并导出</el-button
          >
        </div>
      </template>
    </el-dialog>

    <!-- 导入字典 -->
    <el-dialog
      v-model="importVisible"
      title="导入检查字典"
      width="520px"
      destroy-on-close
    >
      <p class="io-hint">
        支持 JSON / CSV 文件。导入前会先备份当前字典，失败自动回滚。
      </p>
      <el-button plain style="width: 100%" @click="chooseImportFile">
        {{ importFileName || "选择字典文件（.json / .csv）" }}
      </el-button>
      <div v-if="importPreview" class="io-preview">
        <div><b>文件：</b>{{ importFileName }}</div>
        <div>
          <b>将导入：</b>{{ importPreview.categoryCount }} 个分类 ·
          {{ importPreview.itemCount }} 个项目
          <span v-if="importPreview.conflicts.length" class="io-warn">
            （{{ importPreview.conflicts.length }} 个同名项目需处理）
          </span>
        </div>
      </div>
      <el-form v-if="importPreview" label-width="88px" style="margin-top: 14px">
        <el-form-item label="同名处理">
          <el-radio-group v-model="importStrategy">
            <el-radio value="skip">跳过（保留本地）</el-radio>
            <el-radio value="overwrite">覆盖（以文件为准）</el-radio>
            <el-radio value="append">追加为新项目</el-radio>
          </el-radio-group>
        </el-form-item>
        <el-form-item>
          <span class="io-hint">
            覆盖项目定义时，已确认报告的判定与趋势会按新定义重新计算。
          </span>
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="importVisible = false">取消</el-button>
        <el-button
          type="primary"
          :loading="importing"
          :disabled="!importPreview"
          @click="doImport"
        >
          确认导入
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.dict-body {
  display: flex;
  gap: 16px;
  align-items: flex-start;
}

.category-card {
  width: 236px;
  flex-shrink: 0;
}

.items-card {
  flex: 1;
  min-width: 0;
}

.cat-add {
  color: var(--ht-primary);
  cursor: pointer;
}

.cat-toolbar {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.io-hint {
  margin: 0 0 12px;
  font-size: 12px;
  color: var(--ht-text-3, #9ca3af);
  line-height: 1.6;
}

.io-preview {
  margin-top: 12px;
  padding: 12px 14px;
  border-radius: 8px;
  background: var(--ht-surface-muted);
  font-size: 13px;
  line-height: 1.9;
}

.io-warn {
  color: #d97706;
}

.category-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 10px;
  border-radius: 8px;
  cursor: pointer;
  font-size: 14px;
  text-align: left;
  color: var(--ht-text, #374151);
}

/* 大类左对齐；小类相对大类缩进 28px，但同样左对齐、不居中。 */
.group-row {
  padding-left: 12px;
}

.category-row:hover {
  background: var(--ht-surface-muted);
}

.category-row.active {
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
  font-weight: 600;
}

/* 手风琴：grid 高度动画，无需固定高度即可平滑展开/收起。 */
.accordion-panel {
  display: grid;
  grid-template-rows: 0fr;
  transition: grid-template-rows 0.26s cubic-bezier(0.4, 0, 0.2, 1);
}

.accordion-panel.is-open {
  grid-template-rows: 1fr;
}

.accordion-panel-inner {
  overflow: hidden;
  min-height: 0;
}

.accordion-empty {
  padding: 8px 10px 8px 40px;
  font-size: 12px;
  color: var(--ht-text-3, #9ca3af);
}

.chevron {
  flex: 0 0 14px;
  width: 14px;
  margin-right: 4px;
  color: var(--ht-text-3, #9ca3af);
  transition:
    transform 0.26s cubic-bezier(0.4, 0, 0.2, 1),
    color 0.2s ease;
}

.chevron.is-open {
  transform: rotate(180deg);
  color: var(--ht-primary);
}

.sub-row {
  padding-left: 40px;
  font-size: 13px;
}

.group-name {
  font-weight: 600;
}

.cat-name {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: left;
}

.cat-actions {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.count {
  font-size: 12px;
  color: #9ca3af;
}

.cat-btn {
  color: #9ca3af;
  cursor: pointer;
  visibility: hidden;
}

.category-row:hover .cat-btn {
  visibility: visible;
}

.cat-btn:hover {
  color: var(--ht-primary);
}

.cat-btn.disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.ref-range {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
}

.ref-dash {
  color: #9ca3af;
}

.toolbar {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 12px;
}

.hint {
  font-size: 12px;
  color: #9ca3af;
}

/* 移动端：分类卡片由固定侧栏改为全宽顶部，触摸目标增大，操作图标常驻。 */
@media (max-width: 760px) {
  .dict-body {
    flex-direction: column;
    gap: 12px;
  }

  .category-card {
    width: 100%;
  }

  .items-card {
    width: 100%;
  }

  .category-row {
    min-height: 44px;
    padding: 10px 12px;
    font-size: 15px;
  }

  .group-row {
    padding-left: 12px;
  }

  .sub-row {
    padding-left: 40px;
    font-size: 14px;
  }

  /* 触摸设备无 hover，操作图标始终可见。 */
  .cat-btn {
    visibility: visible;
    min-width: 24px;
    min-height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .cat-actions {
    gap: 8px;
  }

  .accordion-empty {
    padding-left: 40px;
  }

  .toolbar {
    flex-wrap: wrap;
  }

  .toolbar .el-input {
    width: 100% !important;
  }
}
</style>

<style>
.export-dialog.el-dialog {
  border-radius: 14px;
}

.export-dialog .el-dialog__header {
  display: none;
}

.export-dialog .el-dialog__body,
.export-dialog .el-dialog__footer {
  padding: 0;
}

.export-shell {
  padding: 20px 22px 18px;
  color: var(--ht-text);
}

.export-head {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}

.export-head-icon {
  width: 32px;
  height: 32px;
  flex-shrink: 0;
  border-radius: 8px;
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
  display: flex;
  align-items: center;
  justify-content: center;
}

.export-head-copy {
  flex: 1;
  min-width: 0;
}

.export-title {
  font-size: 15px;
  font-weight: 500;
  line-height: 1.4;
}

.export-subtitle {
  margin-top: 4px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--ht-text-2);
}

.export-close {
  border: 0;
  background: transparent;
  color: var(--ht-text-3);
  cursor: pointer;
  padding: 2px;
  line-height: 1;
}

.export-close:hover {
  color: var(--ht-text);
}

.export-section-label {
  margin-top: 20px;
  font-size: 12px;
  color: var(--ht-text-2);
}

.export-format-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  margin-top: 10px;
}

.export-format-card {
  appearance: none;
  font-family: inherit;
  text-align: left;
  border: 1px solid var(--ht-border);
  border-radius: 10px;
  background: var(--ht-surface);
  color: var(--ht-text);
  padding: 14px;
  cursor: pointer;
  transition:
    border-color 0.18s ease,
    background 0.18s ease;
}

.export-format-card:hover {
  border-color: var(--ht-border-strong);
}

.export-format-card.active,
.export-format-card.active:hover {
  border-color: var(--ht-primary);
  background: var(--ht-primary-weak);
}

.export-format-card:focus-visible {
  outline: 1px solid var(--ht-primary);
  outline-offset: 2px;
}

.export-format-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.export-radio {
  width: 14px;
  height: 14px;
  flex-shrink: 0;
  border: 1px solid var(--ht-border-strong);
  border-radius: 50%;
  background: transparent;
}

.export-format-card.active .export-radio {
  border: 4px solid var(--ht-primary);
  background: var(--ht-on-accent);
}

.export-format-title {
  font-size: 13px;
  font-weight: 500;
}

.export-badge {
  font-size: 11px;
  line-height: 1.4;
  color: var(--ht-primary);
  background: var(--ht-primary-weak);
  border-radius: 4px;
  padding: 2px 6px;
}

.export-format-card.active .export-badge {
  background: var(--ht-surface);
}

.export-format-desc {
  display: block;
  margin-top: 10px;
  font-size: 12px;
  line-height: 1.5;
  color: var(--ht-text-2);
}

.export-summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 20px;
  padding: 12px 14px;
  border: 1px solid var(--ht-border-soft);
  border-radius: 10px;
  background: var(--ht-surface-subtle);
}

.export-summary-label {
  font-size: 12px;
  color: var(--ht-text-2);
}

.export-summary-value {
  margin-top: 3px;
  font-size: 13px;
  color: var(--ht-text);
}

.export-summary-stats {
  display: flex;
  align-items: center;
  gap: 14px;
}

.export-stat {
  text-align: right;
}

.export-stat-value {
  font-size: 13px;
  font-weight: 500;
  color: var(--ht-text);
}

.export-stat-label {
  margin-top: 2px;
  font-size: 11px;
  color: var(--ht-text-2);
}

.export-stat-divider {
  width: 1px;
  height: 26px;
  background: var(--ht-border);
}

.export-footer {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding: 14px 22px;
  border-top: 1px solid var(--ht-border-soft);
  background: var(--ht-surface-subtle);
}
</style>
