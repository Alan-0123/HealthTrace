<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import { useDictionaryStore } from '@/stores/dictionary';
import { notifyError, notifySuccess } from '@/utils/feedback';
import type { ExamCategory, ExamItem } from '@/types';

/** 与复核页共用同一份字典数据：这里的增删改会立刻反映到复核页。 */
const dictStore = useDictionaryStore();
const categories = computed(() => dictStore.categories);
const items = computed(() => dictStore.items);
const loading = computed(() => dictStore.loading);
const selectedCategoryId = ref<string>('');
const keyword = ref('');

const dialogVisible = ref(false);
const editingId = ref<string>('');
const saving = ref(false);

const form = reactive({
  categoryId: '',
  standardName: '',
  englishName: '',
  abbreviation: '',
  aliases: '',
  defaultUnit: '',
  resultType: 'numeric',
  description: '',
});

const categoryRenameVisible = ref(false);
const categoryRenameId = ref('');
const categoryRenameName = ref('');

const filteredItems = computed(() => {
  const kw = keyword.value.trim().toLowerCase();
  return items.value
    .filter((i) => !selectedCategoryId.value || i.categoryId === selectedCategoryId.value)
    .filter((i) => {
      if (!kw) return true;
      return (
        i.standardName.toLowerCase().includes(kw) ||
        (i.abbreviation ?? '').toLowerCase().includes(kw) ||
        i.aliases.some((a) => a.toLowerCase().includes(kw))
      );
    });
});

const editingCategoryName = computed(
  () => categories.value.find((c) => c.id === selectedCategoryId.value)?.name ?? '',
);

async function load(): Promise<void> {
  try {
    await dictStore.load(true);
    if (
      selectedCategoryId.value &&
      !categories.value.some((c) => c.id === selectedCategoryId.value)
    ) {
      selectedCategoryId.value = '';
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
  editingId.value = '';
  Object.assign(form, {
    categoryId: selectedCategoryId.value || categories.value[0]?.id || '',
    standardName: '',
    englishName: '',
    abbreviation: '',
    aliases: '',
    defaultUnit: '',
    resultType: 'numeric',
    description: '',
  });
  dialogVisible.value = true;
}

function openEdit(item: ExamItem): void {
  editingId.value = item.id;
  Object.assign(form, {
    categoryId: item.categoryId,
    standardName: item.standardName,
    englishName: item.englishName ?? '',
    abbreviation: item.abbreviation ?? '',
    aliases: item.aliases.join('，'),
    defaultUnit: item.defaultUnit ?? '',
    resultType: item.resultType,
    description: item.description ?? '',
  });
  dialogVisible.value = true;
}

async function submitDialog(): Promise<void> {
  if (!form.standardName.trim()) {
    notifyError(new Error('标准项目名称不能为空。'));
    return;
  }
  if (!form.categoryId) {
    notifyError(new Error('请选择所属分类。'));
    return;
  }
  saving.value = true;
  try {
    const aliases = form.aliases
      .split(/[，,]/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (editingId.value) {
      await dictStore.updateItem(editingId.value, {
        categoryId: form.categoryId,
        standardName: form.standardName.trim(),
        englishName: form.englishName.trim(),
        abbreviation: form.abbreviation.trim(),
        aliases,
        defaultUnit: form.defaultUnit.trim(),
        resultType: form.resultType,
        description: form.description.trim(),
      });
      notifySuccess('字典项目已更新，复核页将同步显示最新内容。');
    } else {
      await dictStore.createItem({
        categoryId: form.categoryId,
        standardName: form.standardName.trim(),
        englishName: form.englishName.trim() || null,
        abbreviation: form.abbreviation.trim() || null,
        aliases,
        defaultUnit: form.defaultUnit.trim() || null,
        resultType: form.resultType,
        description: form.description.trim() || null,
      });
      notifySuccess('字典项目已新增，导入识别与复核补充均可使用。');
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
      '删除字典项目',
      { confirmButtonText: '删除', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  try {
    await dictStore.removeItem(item.id);
    notifySuccess('字典项目已删除，复核页同步生效。');
  } catch (err) {
    notifyError(err);
  }
}

/* ------------------------------ 分类改名 / 删除 ------------------------------ */

function openCategoryRename(category: ExamCategory): void {
  categoryRenameId.value = category.id;
  categoryRenameName.value = category.name;
  categoryRenameVisible.value = true;
}

async function submitCategoryRename(): Promise<void> {
  if (!categoryRenameName.value.trim()) {
    notifyError(new Error('分类名称不能为空。'));
    return;
  }
  saving.value = true;
  try {
    await dictStore.renameCategory(categoryRenameId.value, {
      name: categoryRenameName.value.trim(),
    });
    categoryRenameVisible.value = false;
    notifySuccess('分类已改名。');
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

async function removeCategory(category: ExamCategory): Promise<void> {
  if (category.itemCount > 0) {
    notifyError(new Error(`「${category.name}」下还有 ${category.itemCount} 个项目，请先删除或转移。`));
    return;
  }
  try {
    await ElMessageBox.confirm(`确认删除空分类「${category.name}」？`, '删除分类', {
      confirmButtonText: '删除',
      cancelButtonText: '取消',
      type: 'warning',
    });
  } catch {
    return;
  }
  try {
    await dictStore.removeCategory(category.id);
    notifySuccess('分类已删除。');
  } catch (err) {
    notifyError(err);
  }
}

function resultTypeLabel(value: string): string {
  return value === 'qualitative' ? '定性' : '数值';
}

onMounted(load);
</script>

<template>
  <div class="ht-page dict-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">检查字典</h1>
        <p class="ht-page-desc">
          检测项目的标准名、别名与单位对照表；导入识别、补充项目、趋势统计均以此为准。
        </p>
      </div>
      <el-button type="primary" @click="openCreate">
        <SvgIcon name="plus" :size="14" style="margin-right: 4px" />新增项目
      </el-button>
    </div>

    <div class="dict-body">
      <PanelCard title="分类" class="category-card">
        <div
          class="category-row"
          :class="{ active: selectedCategoryId === '' }"
          @click="selectedCategoryId = ''"
        >
          <span>全部项目</span>
          <span class="count">{{ categoryCount('') }}</span>
        </div>
        <div
          v-for="cat in categories"
          :key="cat.id"
          class="category-row"
          :class="{ active: selectedCategoryId === cat.id }"
          @click="selectedCategoryId = cat.id"
        >
          <span class="cat-name">{{ cat.name }}</span>
          <span class="cat-actions">
            <span class="count">{{ categoryCount(cat.id) }}</span>
            <el-icon class="cat-btn" title="改名" @click.stop="openCategoryRename(cat)">
              <SvgIcon name="edit" :size="13" />
            </el-icon>
            <el-icon
              class="cat-btn"
              :class="{ disabled: categoryCount(cat.id) > 0 }"
              title="删除（仅空分类）"
              @click.stop="removeCategory(cat)"
            >
              <SvgIcon name="trash" :size="13" />
            </el-icon>
          </span>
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
          <span class="hint">共 {{ filteredItems.length }} 个项目</span>
        </div>

        <el-table :data="filteredItems" size="small" v-loading="loading" max-height="560">
          <el-table-column prop="standardName" label="标准名" min-width="140" show-overflow-tooltip />
          <el-table-column prop="abbreviation" label="缩写" width="90" show-overflow-tooltip />
          <el-table-column label="别名" min-width="160" show-overflow-tooltip>
            <template #default="{ row }">
              {{ row.aliases.length ? row.aliases.join('，') : '—' }}
            </template>
          </el-table-column>
          <el-table-column label="默认单位" width="100">
            <template #default="{ row }">{{ row.defaultUnit || '—' }}</template>
          </el-table-column>
          <el-table-column label="类型" width="70">
            <template #default="{ row }">{{ resultTypeLabel(row.resultType) }}</template>
          </el-table-column>
          <el-table-column prop="categoryName" label="分类" width="100" />
          <el-table-column label="操作" width="110" fixed="right">
            <template #default="{ row }">
              <el-button link type="primary" size="small" @click="openEdit(row)">编辑</el-button>
              <el-button link type="danger" size="small" @click="removeItem(row)">删除</el-button>
            </template>
          </el-table-column>
          <template #empty>没有匹配的项目</template>
        </el-table>
      </PanelCard>
    </div>

    <el-dialog
      v-model="dialogVisible"
      :title="editingId ? '编辑字典项目' : '新增字典项目'"
      width="520px"
      destroy-on-close
    >
      <el-form label-width="88px">
        <el-form-item label="标准名" required>
          <el-input v-model="form.standardName" maxlength="40" placeholder="如：谷丙转氨酶" />
        </el-form-item>
        <el-form-item label="所属分类" required>
          <el-select v-model="form.categoryId" style="width: 100%">
            <el-option
              v-for="cat in categories"
              :key="cat.id"
              :value="cat.id"
              :label="cat.name"
            />
          </el-select>
        </el-form-item>
        <el-form-item label="英文名">
          <el-input v-model="form.englishName" maxlength="80" placeholder="如：Alanine aminotransferase" />
        </el-form-item>
        <el-form-item label="缩写">
          <el-input v-model="form.abbreviation" maxlength="20" placeholder="如：ALT" />
        </el-form-item>
        <el-form-item label="别名">
          <el-input
            v-model="form.aliases"
            placeholder="用逗号分隔，如：丙氨酸氨基转移酶,GPT"
          />
        </el-form-item>
        <el-form-item label="默认单位">
          <el-input v-model="form.defaultUnit" maxlength="20" placeholder="如：U/L" />
        </el-form-item>
        <el-form-item label="结果类型">
          <el-select v-model="form.resultType" style="width: 100%">
            <el-option label="数值（numeric）" value="numeric" />
            <el-option label="定性（qualitative）" value="qualitative" />
          </el-select>
        </el-form-item>
        <el-form-item label="说明">
          <el-input v-model="form.description" type="textarea" :rows="2" maxlength="200" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="saving" @click="submitDialog">保存</el-button>
      </template>
    </el-dialog>

    <el-dialog v-model="categoryRenameVisible" title="分类改名" width="360px" destroy-on-close>
      <el-form label-width="88px">
        <el-form-item label="分类名称" required>
          <el-input v-model="categoryRenameName" maxlength="20" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="categoryRenameVisible = false">取消</el-button>
        <el-button type="primary" :loading="saving" @click="submitCategoryRename">保存</el-button>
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
  width: 220px;
  flex-shrink: 0;
}

.items-card {
  flex: 1;
  min-width: 0;
}

.category-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 10px;
  border-radius: 8px;
  cursor: pointer;
  font-size: 14px;
  color: var(--ht-text, #374151);
}

.category-row:hover {
  background: var(--ht-surface-muted);
}

.category-row.active {
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
  font-weight: 600;
}

.cat-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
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
</style>
