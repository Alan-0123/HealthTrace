<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import ReportPreview from '@/components/ReportPreview.vue';
import SplitView from '@/components/SplitView.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import AbnormalPill from '@/components/AbnormalPill.vue';
import {
  addCandidateItem,
  confirmCandidate,
  deleteCandidateItem,
  discardCandidate,
  getCandidate,
  rematchCandidateItems,
  setCandidateItemConfirmed,
  updateCandidateHeader,
  updateCandidateItem,
} from '@/api/review';
import { useDictionaryStore } from '@/stores/dictionary';
import { errorMessage } from '@/api/invoke';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { REPORT_TYPES } from '@/types';
import type {
  CandidateItem,
  CandidateItemInput,
  ExamItem,
  ReportCandidate,
  ReportType,
} from '@/types';

const route = useRoute();
const router = useRouter();

/** 字典来自共享 store：复核页与字典管理页看到的是同一份数据。 */
const dictStore = useDictionaryStore();
const dictionary = computed(() => dictStore.items);
const categories = computed(() => dictStore.categories);
/** 本页已按哪个字典版本重匹配过，避免重复计算。 */
const rematchedVersion = ref(0);

const candidateId = computed(() => String(route.params.candidateId ?? ''));
const candidate = ref<ReportCandidate | null>(null);
const loading = ref(false);
const saving = ref(false);
const confirming = ref(false);
const loadError = ref('');

/** 报告基本信息折叠状态：localStorage 记忆，便于腾出屏幕看检测项目。 */
const HEADER_COLLAPSE_KEY = 'healthtrace.review.header-collapsed';
const headerCollapsed = ref(false);
try {
  headerCollapsed.value = localStorage.getItem(HEADER_COLLAPSE_KEY) === '1';
} catch {
  headerCollapsed.value = false;
}
watch(headerCollapsed, (value) => {
  try {
    localStorage.setItem(HEADER_COLLAPSE_KEY, value ? '1' : '0');
  } catch {
    /* 存储不可用时仅本次会话生效 */
  }
});

const header = reactive({
  reportName: '',
  hospitalName: '',
  reportType: '' as ReportType | '',
  examinationDate: '',
});

function asReportType(value: string | null | undefined): ReportType | '' {
  return value && (REPORT_TYPES as string[]).includes(value) ? (value as ReportType) : '';
}

/** 结果列的即时编辑草稿，避免直接改写服务端对象。 */
const resultDrafts = reactive<Record<string, string>>({});

const addVisible = ref(false);
const addDictItemId = ref('');
const addDictFilter = ref('');
const addForm = reactive<CandidateItemInput>({
  itemName: '',
  itemCode: '',
  resultText: '',
  unit: '',
  referenceMin: null,
  referenceMax: null,
  referenceText: '',
  pageNo: 1,
  remark: '',
  dictionaryItemId: null,
});

/* 字典中没有所需项目时，先新增字典项目再补充 */
const newDictVisible = ref(false);
const newDictSaving = ref(false);
const newDictForm = reactive({
  categoryId: '',
  standardName: '',
  abbreviation: '',
  aliases: '',
  defaultUnit: '',
  resultType: 'numeric',
});

const editVisible = ref(false);
const editing = reactive({
  id: '',
  itemName: '',
  itemCode: '',
  resultText: '',
  unit: '',
  referenceMin: null as number | null,
  referenceMax: null as number | null,
  referenceText: '',
  pageNo: 1,
});

const confirmedCount = computed(
  () => (candidate.value?.items ?? []).filter((i) => i.confirmed).length,
);
const totalCount = computed(() => (candidate.value?.items ?? []).length);
const allConfirmed = computed(
  () => totalCount.value > 0 && confirmedCount.value === totalCount.value,
);

async function load(): Promise<void> {
  if (!candidateId.value) return;
  loading.value = true;
  loadError.value = '';
  try {
    const data = await getCandidate(candidateId.value);
    candidate.value = data;
    header.reportName = data.reportName;
    header.hospitalName = data.hospitalName ?? '';
    header.reportType = asReportType(data.reportType);
    header.examinationDate = data.examinationDate ?? '';
    for (const key of Object.keys(resultDrafts)) delete resultDrafts[key];
    for (const item of data.items) resultDrafts[item.id] = item.resultText;
  } catch (err) {
    loadError.value = errorMessage(err);
  } finally {
    loading.value = false;
  }
}

function replaceItem(updated: CandidateItem): void {
  if (!candidate.value) return;
  const index = candidate.value.items.findIndex((i) => i.id === updated.id);
  if (index >= 0) candidate.value.items[index] = updated;
  resultDrafts[updated.id] = updated.resultText;
}

async function saveHeader(): Promise<void> {
  if (!candidate.value) return;
  saving.value = true;
  try {
    await updateCandidateHeader(candidateId.value, {
      reportName: header.reportName.trim() || null,
      hospitalName: header.hospitalName || null,
      reportType: header.reportType || null,
      examinationDate: header.examinationDate || null,
    });
    notifySuccess('报告基本信息已保存。');
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

async function saveResult(item: CandidateItem): Promise<void> {
  const draft = (resultDrafts[item.id] ?? '').trim();
  if (draft === item.resultText) return;
  if (!draft) {
    resultDrafts[item.id] = item.resultText;
    notifyError(new Error('检测结果不能为空。'));
    return;
  }
  try {
    const updated = await updateCandidateItem(item.id, { resultText: draft });
    replaceItem(updated);
  } catch (err) {
    resultDrafts[item.id] = item.resultText;
    notifyError(err);
  }
}

async function toggleConfirmed(item: CandidateItem, value: boolean): Promise<void> {
  try {
    await setCandidateItemConfirmed(item.id, value);
    item.confirmed = value;
  } catch (err) {
    item.confirmed = !value;
    notifyError(err);
  }
}

async function toggleAll(value: boolean): Promise<void> {
  if (!candidate.value) return;
  for (const item of candidate.value.items) {
    if (item.confirmed !== value) {
      await toggleConfirmed(item, value);
    }
  }
}

function openAdd(): void {
  // 打开前强制拉取最新字典：可能在「检查字典」页刚新增/改名。
  void refreshDictionary();
  Object.assign(addForm, {
    itemName: '',
    itemCode: '',
    resultText: '',
    unit: '',
    referenceMin: null,
    referenceMax: null,
    referenceText: '',
    pageNo: candidate.value?.pageCount ?? 1,
    remark: '',
    dictionaryItemId: null,
  });
  addDictItemId.value = '';
  addDictFilter.value = '';
  addVisible.value = true;
}

/** 字典下拉选项：按关键词过滤标准名 / 缩写 / 别名。 */
const dictOptions = computed(() => {
  const kw = addDictFilter.value.trim().toLowerCase();
  return dictionary.value
    .filter((item) => {
      if (!kw) return true;
      return (
        item.standardName.toLowerCase().includes(kw) ||
        (item.abbreviation ?? '').toLowerCase().includes(kw) ||
        item.aliases.some((alias) => alias.toLowerCase().includes(kw))
      );
    })
    .slice(0, 50)
    .map((item) => ({
      id: item.id,
      label: item.abbreviation ? `${item.standardName}（${item.abbreviation}）` : item.standardName,
      category: item.categoryName,
    }));
});

function filterDict(keyword: string): void {
  addDictFilter.value = keyword;
}

function onDictChange(itemId: string): void {
  const hit = dictionary.value.find((i) => i.id === itemId);
  if (!hit) return;
  addForm.itemName = hit.standardName;
  addForm.dictionaryItemId = hit.id;
  addForm.itemCode = hit.abbreviation ?? '';
  // 单位与参考范围以字典定义为权威来源，选中即回显，无需重复录入。
  addForm.unit = hit.defaultUnit ?? '';
  addForm.referenceText = hit.defaultReferenceText ?? '';
  addForm.referenceMin = hit.defaultReferenceMin;
  addForm.referenceMax = hit.defaultReferenceMax;
}

/**
 * 通用检查项目：识别内容仅有结果或图片时，可一键补入候选列表。
 * 按新五类报告类型动态适配：
 * - 检验报告：靠自动解析，不提供快捷添加（空数组 → 按钮隐藏）；
 * - 其余四类：显示该大类下的通用项目。
 * 未识别到类型（历史数据）时展示全部通用项作为兜底。
 */
const QUICK_ITEMS_BY_TYPE: Record<string, string[]> = {
  检验报告: [],
  医学影像: ['影像检查', '检查结果', '检查结论'],
  功能检查: ['心电图诊断', '检查结论'],
  病理诊断: ['病理诊断', '镜下所见', '免疫组化', '检查结论'],
  其他检查: ['检查结果', '检查结论'],
};
const ALL_QUICK_ITEM_NAMES = [
  '影像检查',
  '心电图诊断',
  '病理诊断',
  '镜下所见',
  '免疫组化',
  '检查结果',
  '检查结论',
];

const quickItems = computed(() => {
  const reportType = candidate.value?.reportType ?? '';
  // 检验报告显式返回空数组（隐藏快捷添加）；历史空类型才走兜底。
  const names = reportType
    ? (QUICK_ITEMS_BY_TYPE[reportType] ?? ALL_QUICK_ITEM_NAMES)
    : ALL_QUICK_ITEM_NAMES;
  return names
    .map((name) => dictionary.value.find((i) => i.standardName === name))
    .filter((i): i is ExamItem => Boolean(i))
    .map((i) => ({ id: i.id, name: i.standardName }));
});

/**
 * 快捷添加通用项目：复用「补充项目」弹窗并预选对应字典项。
 * 后端要求结果非空，因此不能直接建空项，需引导用户填写结果后提交；
 * 字典的单位与参考范围由 onDictChange 自动回显。
 */
function onQuickAdd(item: { id: string; name: string; pageNo?: number }): void {
  void refreshDictionary();
  Object.assign(addForm, {
    itemName: item.name,
    itemCode: '',
    resultText: '',
    unit: '',
    referenceMin: null,
    referenceMax: null,
    referenceText: '',
    pageNo: item.pageNo ?? candidate.value?.pageCount ?? 1,
    remark: '',
    dictionaryItemId: null,
  });
  // 预选项可能排在字典前 50 项之外；用其名称作为筛选词，确保出现在下拉选项中，
  // 否则 el-select 找不到对应 option 会直接显示裸 ID。
  addDictFilter.value = item.name;
  addDictItemId.value = item.id;
  onDictChange(item.id);
  addVisible.value = true;
}

function onQuickAddCommand(itemId: string): void {
  const hit = quickItems.value.find((i) => i.id === itemId);
  if (hit) void onQuickAdd(hit);
}

/** 单位展示：识别值缺失时回显已匹配字典项目的定义。 */
function displayUnit(item: CandidateItem): string {
  if (item.unit?.trim()) return item.unit;
  const dict = item.standardItemId ? dictStore.byId(item.standardItemId) : undefined;
  return dict?.defaultUnit || '—';
}

/** 参考范围展示：识别值缺失时回显已匹配字典项目的定义。 */
function displayReference(item: CandidateItem): string {
  if (item.referenceText?.trim()) return item.referenceText;
  if (item.referenceMin !== null && item.referenceMax !== null) {
    return `${item.referenceMin} - ${item.referenceMax}`;
  }
  const dict = item.standardItemId ? dictStore.byId(item.standardItemId) : undefined;
  if (dict?.defaultReferenceText?.trim()) return dict.defaultReferenceText;
  if (dict?.defaultReferenceMin != null && dict?.defaultReferenceMax != null) {
    return `${dict.defaultReferenceMin} - ${dict.defaultReferenceMax}`;
  }
  return '—';
}

function openCreateDict(): void {
  Object.assign(newDictForm, {
    categoryId: '',
    standardName: addDictFilter.value.trim() || addForm.itemName.trim(),
    abbreviation: '',
    aliases: '',
    defaultUnit: addForm.unit?.trim() ?? '',
    resultType: 'numeric',
  });
  newDictVisible.value = true;
}

async function submitCreateDict(): Promise<void> {
  if (!newDictForm.standardName.trim()) {
    notifyError(new Error('标准项目名称不能为空。'));
    return;
  }
  if (!newDictForm.categoryId) {
    notifyError(new Error('请选择所属分类。'));
    return;
  }
  newDictSaving.value = true;
  try {
    const created = await dictStore.createItem({
      categoryId: newDictForm.categoryId,
      standardName: newDictForm.standardName.trim(),
      abbreviation: newDictForm.abbreviation.trim() || null,
      aliases: newDictForm.aliases
        .split(/[，,]/)
        .map((s) => s.trim())
        .filter(Boolean),
      defaultUnit: newDictForm.defaultUnit.trim() || null,
      resultType: newDictForm.resultType,
    });
    addDictItemId.value = created.id;
    onDictChange(created.id);
    newDictVisible.value = false;
    await rematchIfDictionaryChanged();
    notifySuccess('已新增字典项目并选中；未匹配项目已按新字典重新匹配。');
  } catch (err) {
    notifyError(err);
  } finally {
    newDictSaving.value = false;
  }
}

async function submitAdd(): Promise<void> {
  if (!addDictItemId.value) {
    notifyError(new Error('请从检查字典中选择项目；字典中没有时，请先新增字典项目。'));
    return;
  }
  if (!addForm.resultText.trim()) {
    notifyError(new Error('检测结果不能为空。'));
    return;
  }
  const hit = dictionary.value.find((i) => i.id === addDictItemId.value);
  if (!hit) {
    notifyError(new Error('所选字典项目不存在，请重新选择。'));
    return;
  }
  try {
    const created = await addCandidateItem(candidateId.value, {
      ...addForm,
      itemName: hit.standardName,
      dictionaryItemId: hit.id,
    });
    candidate.value?.items.push(created);
    resultDrafts[created.id] = created.resultText;
    addVisible.value = false;
    notifySuccess('已补充检测项目。');
  } catch (err) {
    notifyError(err);
  }
}

function openEdit(item: CandidateItem): void {
  Object.assign(editing, {
    id: item.id,
    itemName: item.itemName,
    itemCode: item.itemCode ?? '',
    resultText: item.resultText,
    unit: item.unit ?? '',
    referenceMin: item.referenceMin,
    referenceMax: item.referenceMax,
    referenceText: item.referenceText ?? '',
    pageNo: item.pageNo,
  });
  editVisible.value = true;
}

async function submitEdit(): Promise<void> {
  try {
    const updated = await updateCandidateItem(editing.id, {
      itemName: editing.itemName.trim(),
      itemCode: editing.itemCode || null,
      resultText: editing.resultText.trim(),
      unit: editing.unit || null,
      referenceMin: editing.referenceMin,
      referenceMax: editing.referenceMax,
      referenceText: editing.referenceText || null,
      pageNo: editing.pageNo,
    });
    replaceItem(updated);
    editVisible.value = false;
    notifySuccess('项目已更新。');
  } catch (err) {
    notifyError(err);
  }
}

async function removeItem(item: CandidateItem): Promise<void> {
  try {
    await ElMessageBox.confirm(`确认删除候选项目「${item.itemName}」？`, '删除项目', {
      confirmButtonText: '删除',
      cancelButtonText: '取消',
      type: 'warning',
    });
  } catch {
    return;
  }
  try {
    await deleteCandidateItem(item.id);
    if (candidate.value) {
      candidate.value.items = candidate.value.items.filter((i) => i.id !== item.id);
    }
    delete resultDrafts[item.id];
  } catch (err) {
    notifyError(err);
  }
}

async function confirmAll(): Promise<void> {
  if (totalCount.value === 0) {
    notifyError(new Error('候选项目为空，请先补充检测项目。'));
    return;
  }
  try {
    await ElMessageBox.confirm(
      `将把当前 ${totalCount.value} 个候选项目写入正式检测结果，并建立报告记录。确认后不可再修改识别结果。`,
      '全部确认并保存',
      { confirmButtonText: '确认保存', cancelButtonText: '再检查一下', type: 'warning' },
    );
  } catch {
    return;
  }
  confirming.value = true;
  try {
    const outcome = await confirmCandidate(candidateId.value, {
      reportName: header.reportName.trim() || null,
      hospitalName: header.hospitalName || null,
      reportType: header.reportType || null,
      examinationDate: header.examinationDate || null,
    });
    notifySuccess(
      `已保存为正式报告：${outcome.resultCount} 个检测项目，其中 ${outcome.abnormalCount} 项异常。`,
    );
    await router.replace({ name: 'report-detail', params: { id: outcome.reportId } });
  } catch (err) {
    notifyError(err);
  } finally {
    confirming.value = false;
  }
}

async function discard(): Promise<void> {
  try {
    await ElMessageBox.confirm(
      '丢弃会直接删除本次识别结果、导入任务记录与已加密的原始文件，无法恢复。',
      '丢弃本次识别',
      { confirmButtonText: '确认丢弃', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  try {
    await discardCandidate(candidateId.value);
    notifySuccess('已丢弃本次识别结果。');
    router.replace({ name: 'import' });
  } catch (err) {
    notifyError(err);
  }
}

function onToggleAll(value: unknown): void {
  void toggleAll(Boolean(value));
}

function onToggleItem(item: CandidateItem, value: unknown): void {
  item.confirmed = Boolean(value);
  void toggleConfirmed(item, Boolean(value));
}

/**
 * 重新拉取字典；若字典内容有变化，请后端把「未匹配且未人工编辑」的候选项目重匹配一次，
 * 保证复核页与字典数据始终一致。
 */
async function refreshDictionary(): Promise<void> {
  try {
    await dictStore.load(true);
  } catch {
    // 后台静默刷新失败（如已锁定）不打断复核流程，等下次聚焦再试。
    return;
  }
  await rematchIfDictionaryChanged();
}

async function rematchIfDictionaryChanged(): Promise<void> {
  if (!candidate.value) return;
  const targetVersion = dictStore.version;
  if (targetVersion === rematchedVersion.value) return;
  try {
    const updated = await rematchCandidateItems(candidateId.value);
    const drafts: Record<string, string> = { ...resultDrafts };
    candidate.value = updated;
    for (const key of Object.keys(resultDrafts)) delete resultDrafts[key];
    for (const item of updated.items) {
      resultDrafts[item.id] = drafts[item.id] ?? item.resultText;
    }
    rematchedVersion.value = targetVersion;
  } catch {
    // 重匹配失败不影响人工复核，用户仍可手动选择字典项目；下次刷新会重试。
  }
}

function onWindowFocus(): void {
  void refreshDictionary();
}

function onVisibilityChange(): void {
  if (document.visibilityState === 'visible') void refreshDictionary();
}

onMounted(async () => {
  await load();
  await dictStore.load(true).catch(() => undefined);
  await rematchIfDictionaryChanged();
  window.addEventListener('focus', onWindowFocus);
  document.addEventListener('visibilitychange', onVisibilityChange);
});

onBeforeUnmount(() => {
  window.removeEventListener('focus', onWindowFocus);
  document.removeEventListener('visibilitychange', onVisibilityChange);
});

// 同一路由内切换到另一份候选（复用组件实例）时重新加载，避免展示上一份数据。
watch(candidateId, async () => {
  rematchedVersion.value = 0;
  await load();
  await refreshDictionary();
});

// 字典内容一有变化（本页新增、字典页新增/改名/删除），立即重匹配并刷新界面。
watch(
  () => dictStore.version,
  () => {
    void rematchIfDictionaryChanged();
  },
);
</script>

<template>
  <div class="review-page">
    <div class="page-head">
      <div>
        <el-button text size="small" @click="router.push({ name: 'import' })">
          <SvgIcon name="chevron-left" :size="14" style="margin-right: 4px" />返回导入
        </el-button>
        <h1 class="ht-page-title">识别结果复核</h1>
        <p class="ht-page-desc">
          {{ candidate?.memberName ?? '—' }} · {{ candidate?.ocrEngine ?? '—' }} ·
          {{ candidate?.pageCount ?? 0 }} 页 · 候选数据尚未写入正式结果
        </p>
      </div>
      <div class="head-actions">
        <el-button :disabled="confirming" @click="discard">丢弃</el-button>
        <el-button :loading="saving" @click="saveHeader">保存基本信息</el-button>
        <el-button type="primary" :loading="confirming" @click="confirmAll">
          全部确认并保存
        </el-button>
      </div>
    </div>

    <div v-if="loadError" class="ht-card ht-card-pad error-card">{{ loadError }}</div>

    <SplitView v-else v-loading="loading" :initial="46" :min="28" :max="72" persist-key="review">
      <template #left>
        <section class="ht-card left">
          <ReportPreview
            :candidate-id="candidateId"
            :quick-items="quickItems"
            @quick-add="onQuickAdd"
          />
        </section>
      </template>

      <template #right>
        <section class="right">
        <PanelCard
          title="报告基本信息"
          subtitle="可直接修改，识别有误时请手动纠正"
          collapsible
          v-model:collapsed="headerCollapsed"
        >
          <el-form label-width="76px" size="default">
            <el-form-item label="报告名称">
              <el-input v-model="header.reportName" maxlength="80" />
            </el-form-item>
            <el-row :gutter="12">
              <el-col :span="12">
                <el-form-item label="医院">
                  <el-input v-model="header.hospitalName" maxlength="60" placeholder="未识别" />
                </el-form-item>
              </el-col>
              <el-col :span="12">
                <el-form-item label="检查类型">
                  <el-select v-model="header.reportType" placeholder="请选择检查类型">
                    <el-option v-for="t in REPORT_TYPES" :key="t" :value="t" :label="t" />
                  </el-select>
                </el-form-item>
              </el-col>
            </el-row>
            <el-form-item label="检查日期">
              <el-date-picker
                v-model="header.examinationDate"
                type="datetime"
                format="YYYY-MM-DD HH:mm:ss"
                time-format="HH:mm:ss"
                value-format="YYYY-MM-DD HH:mm:ss"
                placeholder="选择检查日期"
                style="width: 100%"
              />
            </el-form-item>
          </el-form>
        </PanelCard>

        <PanelCard
          title="检测项目"
          :subtitle="`已确认 ${confirmedCount} / ${totalCount} 项 · 共 ${candidate?.items.length ?? 0} 个候选项目`"
        >
          <template #extra>
            <el-checkbox
              :model-value="allConfirmed"
              :disabled="totalCount === 0"
              @change="onToggleAll"
            >
              全选
            </el-checkbox>
            <el-dropdown v-if="quickItems.length" @command="onQuickAddCommand">
              <el-button size="small">快捷添加</el-button>
              <template #dropdown>
                <el-dropdown-menu>
                  <el-dropdown-item
                    v-for="item in quickItems"
                    :key="item.id"
                    :command="item.id"
                  >
                    {{ item.name }}
                  </el-dropdown-item>
                </el-dropdown-menu>
              </template>
            </el-dropdown>
            <el-button size="small" @click="openAdd">
              <SvgIcon name="plus" :size="14" style="margin-right: 4px" />补充项目
            </el-button>
          </template>

          <el-table
            :data="candidate?.items ?? []"
            size="small"
            max-height="440"
            :empty-text="
              quickItems.length
                ? '未识别到检测项目，可使用“快捷添加”补入通用项目，或点击“补充项目”手动录入'
                : '未识别到检测项目，请点击“补充项目”手动录入'
            "
          >
            <el-table-column width="46" align="center">
              <template #default="{ row }">
                <el-checkbox
                  :model-value="row.confirmed"
                  @change="onToggleItem(row, $event)"
                />
              </template>
            </el-table-column>
            <el-table-column label="检测项目" min-width="170">
              <template #default="{ row }">
                <div class="item-name">
                  {{ row.itemName }}
                  <span v-if="row.itemCode" class="code">{{ row.itemCode }}</span>
                  <el-tag
                    v-if="!row.standardItemId"
                    size="small"
                    type="warning"
                    effect="plain"
                    class="unmapped-tag"
                  >未匹配</el-tag>
                </div>
                <div v-if="row.rawText" class="raw" :title="row.rawText">{{ row.rawText }}</div>
              </template>
            </el-table-column>
            <el-table-column label="结果" width="118">
              <template #default="{ row }">
                <el-input
                  v-model="resultDrafts[row.id]"
                  size="small"
                  @blur="saveResult(row)"
                  @keyup.enter="saveResult(row)"
                />
              </template>
            </el-table-column>
            <el-table-column label="单位" width="86">
              <template #default="{ row }">
                <span class="ht-muted">{{ displayUnit(row) }}</span>
              </template>
            </el-table-column>
            <el-table-column label="参考范围" width="118">
              <template #default="{ row }">
                <span class="ht-num">{{ displayReference(row) }}</span>
              </template>
            </el-table-column>
            <el-table-column label="判定" width="76" align="center">
              <template #default="{ row }">
                <AbnormalPill :status="row.abnormalStatus" />
              </template>
            </el-table-column>
            <el-table-column label="置信度" width="86" align="center">
              <template #default="{ row }">
                <span class="ht-num" :class="row.confidence < 0.6 ? 'low-conf' : ''">
                  {{ Math.round(row.confidence * 100) }}%
                </span>
              </template>
            </el-table-column>
            <el-table-column label="操作" width="120" fixed="right">
              <template #default="{ row }">
                <el-button text size="small" @click="openEdit(row)">编辑</el-button>
                <el-button text size="small" type="danger" @click="removeItem(row)">删除</el-button>
              </template>
            </el-table-column>
          </el-table>

          <p class="note">
            <SvgIcon name="info" :size="13" color="#8492A6" />
            带勾选的候选项目才会写入正式结果；标记「未匹配」的项目不在检查字典中，建议编辑订正或到检查字典中补充项目，否则无法参与跨报告趋势统计。
          </p>
        </PanelCard>
        </section>
      </template>
    </SplitView>

    <el-dialog v-model="addVisible" title="补充检测项目" width="520px" destroy-on-close>
      <el-form label-width="88px">
        <el-form-item label="项目名称" required>
          <el-select
            v-model="addDictItemId"
            filterable
            :filter-method="filterDict"
            placeholder="输入名称 / 缩写 / 别名，从检查字典中选择"
            style="width: 100%"
            @change="onDictChange"
          >
            <el-option
              v-for="opt in dictOptions"
              :key="opt.id"
              :value="opt.id"
              :label="opt.label"
            >
              <span>{{ opt.label }}</span>
              <span class="dict-opt-cat">{{ opt.category }}</span>
            </el-option>
          </el-select>
          <div class="dict-missing">
            字典中没有所需项目？
            <el-button link type="primary" @click="openCreateDict">先新增字典项目</el-button>
          </div>
        </el-form-item>
        <el-form-item label="英文缩写">
          <el-input v-model="addForm.itemCode" maxlength="12" placeholder="如：ALT" />
        </el-form-item>
        <el-form-item label="检测结果" required>
          <el-input v-model="addForm.resultText" placeholder="数值或定性结果" />
        </el-form-item>
        <el-row :gutter="12">
          <el-col :span="12">
            <el-form-item label="单位">
              <el-input v-model="addForm.unit" placeholder="如：U/L" />
            </el-form-item>
          </el-col>
          <el-col :span="12">
            <el-form-item label="页码">
              <el-input-number v-model="addForm.pageNo" :min="1" :max="999" style="width: 100%" />
            </el-form-item>
          </el-col>
        </el-row>
        <el-row :gutter="12">
          <el-col :span="12">
            <el-form-item label="参考下限">
              <el-input-number v-model="addForm.referenceMin" :precision="2" :step="0.1" style="width: 100%" />
            </el-form-item>
          </el-col>
          <el-col :span="12">
            <el-form-item label="参考上限">
              <el-input-number v-model="addForm.referenceMax" :precision="2" :step="0.1" style="width: 100%" />
            </el-form-item>
          </el-col>
        </el-row>
        <el-form-item label="参考原文">
          <el-input v-model="addForm.referenceText" placeholder="如：9.0-50.0" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="addVisible = false">取消</el-button>
        <el-button type="primary" @click="submitAdd">添加</el-button>
      </template>
    </el-dialog>

    <el-dialog v-model="newDictVisible" title="新增字典项目" width="460px" destroy-on-close append-to-body>
      <p class="dict-hint">新增后该项目进入检查字典，本次补充与后续导入识别均可使用。</p>
      <el-form label-width="88px">
        <el-form-item label="标准名" required>
          <el-input v-model="newDictForm.standardName" maxlength="40" placeholder="如：超敏C反应蛋白" />
        </el-form-item>
        <el-form-item label="所属分类" required>
          <el-select v-model="newDictForm.categoryId" style="width: 100%" placeholder="选择分类">
            <el-option v-for="cat in categories" :key="cat.id" :value="cat.id" :label="cat.name" />
          </el-select>
        </el-form-item>
        <el-form-item label="缩写">
          <el-input v-model="newDictForm.abbreviation" maxlength="20" placeholder="如：hs-CRP" />
        </el-form-item>
        <el-form-item label="别名">
          <el-input v-model="newDictForm.aliases" placeholder="用逗号分隔其他叫法" />
        </el-form-item>
        <el-form-item label="默认单位">
          <el-input v-model="newDictForm.defaultUnit" maxlength="20" placeholder="如：mg/L" />
        </el-form-item>
        <el-form-item label="结果类型">
          <el-select v-model="newDictForm.resultType" style="width: 100%">
            <el-option label="数值（numeric）" value="numeric" />
            <el-option label="定性（qualitative）" value="qualitative" />
          </el-select>
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="newDictVisible = false">取消</el-button>
        <el-button type="primary" :loading="newDictSaving" @click="submitCreateDict">
          新增并选用
        </el-button>
      </template>
    </el-dialog>

    <el-dialog v-model="editVisible" title="编辑检测项目" width="520px" destroy-on-close>
      <el-form label-width="88px">
        <el-form-item label="项目名称">
          <el-input v-model="editing.itemName" />
        </el-form-item>
        <el-form-item label="英文缩写">
          <el-input v-model="editing.itemCode" maxlength="12" />
        </el-form-item>
        <el-form-item label="检测结果">
          <el-input v-model="editing.resultText" />
        </el-form-item>
        <el-form-item label="单位">
          <el-input v-model="editing.unit" />
        </el-form-item>
        <el-row :gutter="12">
          <el-col :span="12">
            <el-form-item label="参考下限">
              <el-input-number v-model="editing.referenceMin" :precision="2" :step="0.1" style="width: 100%" />
            </el-form-item>
          </el-col>
          <el-col :span="12">
            <el-form-item label="参考上限">
              <el-input-number v-model="editing.referenceMax" :precision="2" :step="0.1" style="width: 100%" />
            </el-form-item>
          </el-col>
        </el-row>
        <el-form-item label="参考原文">
          <el-input v-model="editing.referenceText" />
        </el-form-item>
        <el-form-item label="页码">
          <el-input-number v-model="editing.pageNo" :min="1" :max="999" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="editVisible = false">取消</el-button>
        <el-button type="primary" @click="submitEdit">保存</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.review-page {
  padding: 16px 20px 28px;
  height: 100%;
  display: flex;
  flex-direction: column;
}

.page-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 14px;
}

.page-head .ht-page-title {
  margin-top: 6px;
}

.head-actions {
  display: flex;
  gap: 8px;
  flex: none;
}

.left {
  overflow: hidden;
  min-height: 420px;
  height: 100%;
  display: flex;
  padding: 8px;
}

.left :deep(.preview) {
  width: 100%;
}

.right {
  display: flex;
  flex-direction: column;
  gap: 14px;
  overflow-y: auto;
  padding-right: 2px;
}

.item-name {
  font-size: 12.5px;
  font-weight: 500;
}

.code {
  margin-left: 6px;
  font-size: 11px;
  color: var(--ht-text-2);
  background: var(--ht-surface-muted);
  border-radius: 4px;
  padding: 0 4px;
}

.raw {
  margin-top: 2px;
  font-size: 11px;
  color: var(--ht-text-4);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 210px;
}

.low-conf {
  color: var(--ht-high);
}

.note {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 12px 0 0;
  font-size: 11.5px;
  color: var(--ht-text-2);
}

.error-card {
  color: var(--ht-danger);
  font-size: 13px;
}


.dict-opt-cat {
  float: right;
  font-size: 12px;
  color: #9ca3af;
}

.dict-missing {
  width: 100%;
  margin-top: 4px;
  font-size: 12px;
  color: #9ca3af;
}

.dict-hint {
  margin: 0 0 12px;
  font-size: 12px;
  color: #6b7280;
}

.unmapped-tag {
  margin-left: 6px;
}
</style>
