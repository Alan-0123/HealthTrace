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
import { loadReportType, saveReportType } from '@/composables/useReportTypeSync';
import { requestCloseTab } from '@/composables/useNavTabs';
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
    // 检查类型以候选记录为准；为空时回落到共享偏好，避免两页显示不一致。
    header.reportType = asReportType(data.reportType) || (await loadReportType());
    header.examinationDate = data.examinationDate ?? '';
    for (const key of Object.keys(resultDrafts)) delete resultDrafts[key];
    for (const item of data.items) resultDrafts[item.id] = item.resultText;
  } catch (err) {
    loadError.value = errorMessage(err);
  } finally {
    loading.value = false;
  }
}

/** 从导入页返回时同步那边的检查类型改动。 */
async function syncReportTypeFromPreference(): Promise<void> {
  const latest = await loadReportType();
  if (latest && latest !== header.reportType) header.reportType = latest;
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
    // 同步到共享偏好，导入页下次进入即看到同一检查类型。
    if (header.reportType) await saveReportType(header.reportType);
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
 * 快捷添加：始终显示，点击展开完整字典树（大类 → 子类 → 项目）。
 *
 * 相比旧实现（按报告类型只给 2–4 个通用项、检验报告直接隐藏），
 * 现改为全量字典可选并支持搜索，用户可直接定位任意项目。
 *
 * 折叠策略：默认全部收起，只显示大类；展开大类后显示其下子类，
 * 再展开子类才显示项目，避免 80+ 项目一次性平铺难以选择。
 * 搜索时自动展开命中项所在的大类与子类，保证搜索结果立即可见。
 */
const quickPickerVisible = ref(false);
const quickKeyword = ref('');

interface QuickTreeNode {
  /** 子分类名（大类下的一级），用于分组标题。 */
  label: string;
  /** 对应字典分类 ID，空子类点击占位时用于预填「所属分类」。 */
  categoryId: string;
  items: { id: string; name: string; unit: string }[];
}

interface QuickTreeGroup {
  /** 大分类名。 */
  label: string;
  children: QuickTreeNode[];
}

/** 构建完整字典树：大分类 → 子分类 → 项目，并应用搜索过滤。 */
const quickTree = computed<QuickTreeGroup[]>(() => {
  const kw = quickKeyword.value.trim().toLowerCase();
  const cats = categories.value;
  const byParent = new Map<string, typeof cats>();
  for (const c of cats) {
    const key = c.parentId ?? '';
    const list = byParent.get(key) ?? [];
    list.push(c);
    byParent.set(key, list);
  }
  const match = (name: string): boolean => !kw || name.toLowerCase().includes(kw);

  const groups: QuickTreeGroup[] = [];
  for (const big of cats.filter((c) => !c.parentId)) {
    const subs: QuickTreeNode[] = [];
    for (const sub of (byParent.get(big.id) ?? []).slice().sort((a, b) => a.sortOrder - b.sortOrder)) {
      const items = dictionary.value
        .filter((i) => i.categoryId === sub.id && match(i.standardName))
        .map((i) => ({ id: i.id, name: i.standardName, unit: i.defaultUnit ?? '' }));
      // 空子类也要露出：未搜索时全部保留，搜索时仅保留名称命中的子类。
      if (items.length || !kw || match(sub.name)) {
        subs.push({ label: sub.name, categoryId: sub.id, items });
      }
    }
    // 大分类下直接挂项目的情况（无子分类）也要展示。
    const direct = dictionary.value
      .filter((i) => i.categoryId === big.id && match(i.standardName))
      .map((i) => ({ id: i.id, name: i.standardName, unit: i.defaultUnit ?? '' }));
    if (direct.length) subs.unshift({ label: big.name, categoryId: big.id, items: direct });
    if (subs.length) groups.push({ label: big.name, children: subs });
  }
  return groups;
});

const quickTreeCount = computed(() =>
  quickTree.value.reduce(
    (sum, g) => sum + g.children.reduce((s, c) => s + c.items.length, 0),
    0,
  ),
);

/* ---------------------- 折叠状态 ---------------------- */

/** 已展开的大类名集合。 */
const expandedGroups = ref<Set<string>>(new Set());
/** 已展开的子类键集合，键为 `大类名/子类名`。 */
const expandedSubs = ref<Set<string>>(new Set());

const isSearching = computed(() => quickKeyword.value.trim().length > 0);

function subKey(group: string, sub: string): string {
  return `${group}/${sub}`;
}

/** 搜索时强制展开所有命中分组，让结果立即可见。 */
const groupOpen = (label: string): boolean =>
  isSearching.value || expandedGroups.value.has(label);

const subOpen = (group: string, sub: string): boolean =>
  isSearching.value || expandedSubs.value.has(subKey(group, sub));

/** 分组下项目总数（用于折叠标题的计数徽标）。 */
function groupItemCount(group: QuickTreeGroup): number {
  return group.children.reduce((sum, c) => sum + c.items.length, 0);
}

function toggleGroup(label: string): void {
  const next = new Set(expandedGroups.value);
  if (next.has(label)) next.delete(label);
  else next.add(label);
  expandedGroups.value = next;
}

function toggleSub(group: string, sub: string): void {
  const key = subKey(group, sub);
  const next = new Set(expandedSubs.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  expandedSubs.value = next;
}

/** 展开全部 / 全部收起（搜索状态下禁用，避免与强制展开冲突）。 */
function expandAllGroups(): void {
  expandedGroups.value = new Set(quickTree.value.map((g) => g.label));
  const subs = new Set<string>();
  for (const g of quickTree.value) {
    for (const s of g.children) subs.add(subKey(g.label, s.label));
  }
  expandedSubs.value = subs;
}

function collapseAllGroups(): void {
  expandedGroups.value = new Set();
  expandedSubs.value = new Set();
}

function openQuickPicker(): void {
  void refreshDictionary();
  quickKeyword.value = '';
  // 打开时全部收起，先让用户看到大类概览。
  collapseAllGroups();
  quickPickerVisible.value = true;
}

function pickQuickItem(itemId: string): void {
  quickPickerVisible.value = false;
  const hit = dictionary.value.find((i) => i.id === itemId);
  if (!hit) return;
  void onQuickAdd({ id: hit.id, name: hit.standardName });
}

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

function openCreateDict(categoryId = '', presetName?: string): void {
  Object.assign(newDictForm, {
    categoryId,
    standardName: presetName ?? (addDictFilter.value.trim() || addForm.itemName.trim()),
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

/* ------------------------------ 批量删除选中 ------------------------------ */

/** 表格内用于批量删除的独立选择集，与「已确认」语义分离，互不影响。 */
const selectedIds = ref<Set<string>>(new Set());
const deletingSelected = ref(false);

const selectedCount = computed(() => selectedIds.value.size);
const allSelected = computed(
  () => totalCount.value > 0 && selectedIds.value.size === totalCount.value,
);

function isSelected(id: string): boolean {
  return selectedIds.value.has(id);
}

function onToggleSelect(id: string, checked: boolean): void {
  const next = new Set(selectedIds.value);
  if (checked) next.add(id);
  else next.delete(id);
  selectedIds.value = next;
}

function onToggleSelectAll(checked: boolean): void {
  selectedIds.value = checked
    ? new Set((candidate.value?.items ?? []).map((i) => i.id))
    : new Set();
}

/**
 * 批量删除选中候选项目。
 *
 * 后端只提供单条删除接口，这里逐条调用并在本地一次性移除；
 * 任一条失败即停止并提示，已删除的不回滚（与单条删除行为一致）。
 */
async function removeSelected(): Promise<void> {
  const ids = Array.from(selectedIds.value);
  if (ids.length === 0) return;
  const names = (candidate.value?.items ?? [])
    .filter((i) => selectedIds.value.has(i.id))
    .map((i) => i.itemName);
  const preview = names.slice(0, 5).join('、') + (names.length > 5 ? ` 等 ${names.length} 项` : '');
  try {
    await ElMessageBox.confirm(
      `确认删除选中的 ${ids.length} 个候选项目？\n\n${preview}\n\n删除后需重新识别或手动补充。`,
      '删除选中项目',
      { confirmButtonText: '删除', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  deletingSelected.value = true;
  try {
    for (const id of ids) {
      await deleteCandidateItem(id);
      delete resultDrafts[id];
    }
    if (candidate.value) {
      candidate.value.items = candidate.value.items.filter((i) => !selectedIds.value.has(i.id));
    }
    selectedIds.value = new Set();
    notifySuccess(`已删除 ${ids.length} 个候选项目。`);
  } catch (err) {
    notifyError(err);
    await load();
    selectedIds.value = new Set();
  } finally {
    deletingSelected.value = false;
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
    // 候选已终结：先请求关闭本页标签，再回到导入页继续下一份。
    requestCloseTab(route.path);
    await router.replace({ name: 'import' });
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
    requestCloseTab(route.path);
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
  // 导入页可能修改了检查类型，聚焦时同步过来。
  void syncReportTypeFromPreference();
}

function onVisibilityChange(): void {
  if (document.visibilityState === 'visible') {
    void refreshDictionary();
    void syncReportTypeFromPreference();
  }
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
            :quick-items="[]"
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
            <el-button size="small" @click="openQuickPicker">
              <SvgIcon name="plus" :size="14" style="margin-right: 4px" />快捷添加
            </el-button>
            <el-button
              size="small"
              type="danger"
              plain
              :disabled="selectedCount === 0"
              :loading="deletingSelected"
              @click="removeSelected"
            >
              删除选中{{ selectedCount ? `（${selectedCount}）` : '' }}
            </el-button>
            <el-button size="small" @click="openAdd">
              <SvgIcon name="plus" :size="14" style="margin-right: 4px" />补充项目
            </el-button>
          </template>

          <el-table
            :data="candidate?.items ?? []"
            size="small"
            max-height="440"
            empty-text="未识别到检测项目，可使用“快捷添加”从字典中选择，或点击“补充项目”手动录入"
          >
            <el-table-column width="46" align="center">
              <template #header>
                <el-checkbox
                  :model-value="allSelected"
                  :disabled="totalCount === 0"
                  @change="onToggleSelectAll"
                />
              </template>
              <template #default="{ row }">
                <el-checkbox
                  :model-value="isSelected(row.id)"
                  @change="onToggleSelect(row.id, $event)"
                />
              </template>
            </el-table-column>
            <el-table-column width="46" align="center" label="确认">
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

    <el-dialog v-model="quickPickerVisible" title="快捷添加检测项目" width="560px" destroy-on-close>
      <el-input
        v-model="quickKeyword"
        placeholder="搜索项目名称 / 缩写…"
        clearable
        style="margin-bottom: 10px"
      />
      <div class="quick-toolbar">
        <span class="quick-total">共 {{ quickTreeCount }} 个项目</span>
        <span class="quick-actions">
          <el-button
            link
            type="primary"
            size="small"
            :disabled="isSearching"
            @click="expandAllGroups"
          >展开全部</el-button>
          <el-button
            link
            type="primary"
            size="small"
            :disabled="isSearching"
            @click="collapseAllGroups"
          >全部收起</el-button>
        </span>
      </div>
      <div class="quick-tree">
        <div v-for="group in quickTree" :key="group.label" class="quick-group-block">
          <!-- 大分类：折叠头 -->
          <div
            class="quick-group"
            :class="{ open: groupOpen(group.label) }"
            role="button"
            :aria-expanded="groupOpen(group.label)"
            @click="toggleGroup(group.label)"
          >
            <span class="quick-caret">›</span>
            <span class="quick-group-name">{{ group.label }}</span>
            <span class="quick-count">{{ groupItemCount(group) }}</span>
          </div>

          <div v-show="groupOpen(group.label)" class="quick-group-body">
            <template v-for="sub in group.children" :key="`${group.label}-${sub.label}`">
              <!-- 子分类：折叠头 -->
              <div
                class="quick-sub"
                :class="{ open: subOpen(group.label, sub.label), empty: sub.items.length === 0 }"
                role="button"
                :aria-expanded="subOpen(group.label, sub.label)"
                @click.stop="toggleSub(group.label, sub.label)"
              >
                <span class="quick-caret">›</span>
                <span>{{ sub.label }}</span>
                <span class="quick-count">{{ sub.items.length || '空' }}</span>
              </div>

              <div v-show="subOpen(group.label, sub.label)" class="quick-sub-body">
                <div
                  v-for="item in sub.items"
                  :key="item.id"
                  class="quick-item"
                  @click.stop="pickQuickItem(item.id)"
                >
                  <span>{{ item.name }}</span>
                  <span class="quick-unit">{{ item.unit || '—' }}</span>
                </div>
                <div
                  v-if="sub.items.length === 0"
                  class="quick-item quick-item-empty"
                  @click.stop="openCreateDict(sub.categoryId, '')"
                >
                  <span>暂无项目，点击新增</span>
                  <span class="quick-unit">＋</span>
                </div>
              </div>
            </template>
          </div>
        </div>
        <p v-if="quickTree.length === 0" class="quick-empty">
          未找到匹配项目；可在「检查字典」页面新增后再试。
        </p>
      </div>
      <template #footer>
        <span class="quick-hint">
          {{
            isSearching
              ? '搜索中已自动展开匹配项'
              : '点击大类 / 子类展开，点击项目即可补充；空子类可直接新增项目'
          }}
        </span>
        <el-button @click="quickPickerVisible = false">取消</el-button>
      </template>
    </el-dialog>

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
          <el-input v-model="addForm.resultText" type="textarea" placeholder="数值或定性结果" />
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
/* 快捷添加字典树 */
.quick-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 6px;
}

.quick-total {
  font-size: 12px;
  color: var(--ht-text-3, #9ca3af);
}

.quick-actions {
  display: inline-flex;
  gap: 4px;
}

.quick-tree {
  max-height: 400px;
  overflow: auto;
  padding-right: 4px;
}

/* 大分类折叠头：整行可点，悬停高亮，展开时文字变主题色 */
.quick-group {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 8px;
  border-radius: 7px;
  font-size: 13px;
  font-weight: 600;
  color: var(--ht-text, #374151);
  cursor: pointer;
  user-select: none;
  transition: background 0.15s ease, color 0.15s ease;
}

.quick-group:hover {
  background: var(--ht-surface-muted, rgba(148, 163, 184, 0.12));
}

.quick-group.open {
  color: var(--ht-primary, #5b8def);
}

.quick-group-name {
  flex: 1;
  text-align: left;
}

/* 折叠箭头：收起时指向右，展开时旋转 90° 指向下 */
.quick-caret {
  flex: 0 0 12px;
  width: 12px;
  font-size: 14px;
  line-height: 1;
  color: var(--ht-text-3, #9ca3af);
  transition: transform 0.2s ease, color 0.15s ease;
}

.quick-group.open .quick-caret,
.quick-sub.open .quick-caret {
  transform: rotate(90deg);
  color: var(--ht-primary, #5b8def);
}

.quick-count {
  font-size: 11px;
  font-weight: 500;
  color: var(--ht-text-3, #9ca3af);
  background: var(--ht-surface-muted, rgba(148, 163, 184, 0.14));
  border-radius: 9px;
  padding: 1px 7px;
  min-width: 22px;
  text-align: center;
}

.quick-group-body {
  padding-left: 10px;
}

/* 子分类折叠头 */
.quick-sub {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 6px 8px;
  border-radius: 6px;
  font-size: 12.5px;
  color: var(--ht-text-2, #6b7280);
  cursor: pointer;
  user-select: none;
  transition: background 0.15s ease, color 0.15s ease;
}

.quick-sub:hover {
  background: var(--ht-surface-muted, rgba(148, 163, 184, 0.1));
}

.quick-sub.open {
  color: var(--ht-primary, #5b8def);
}

.quick-sub.empty {
  color: var(--ht-text-3, #9ca3af);
}

.quick-sub > span:nth-child(2) {
  flex: 1;
  text-align: left;
}

.quick-sub-body {
  padding-left: 16px;
}

.quick-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 6px 10px;
  border-radius: 6px;
  font-size: 13px;
  color: var(--ht-text, #374151);
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.quick-item:hover {
  background: var(--ht-primary-weak, rgba(91, 141, 239, 0.14));
  color: var(--ht-primary, #5b8def);
}

.quick-item-empty {
  color: var(--ht-text-3, #9ca3af);
  border: 1px dashed var(--ht-border, rgba(148, 163, 184, 0.35));
  margin-top: 2px;
}

.quick-unit {
  font-size: 11.5px;
  color: var(--ht-text-3, #9ca3af);
}

.quick-empty {
  text-align: center;
  color: var(--ht-text-3, #9ca3af);
  font-size: 12.5px;
  padding: 18px 0;
  margin: 0;
}

.quick-hint {
  float: left;
  font-size: 12px;
  color: var(--ht-text-3, #9ca3af);
  line-height: 32px;
}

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
