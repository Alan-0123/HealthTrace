<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import ReportPreview from '@/components/ReportPreview.vue';
import SplitView from '@/components/SplitView.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import AbnormalPill from '@/components/AbnormalPill.vue';
import { deleteReport, getReportDetail, setReportCategory, updateReport } from '@/api/report';
import { useDictionaryStore } from '@/stores/dictionary';
import { errorMessage } from '@/api/invoke';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { formatDate, formatDateTime, formatFileSize } from '@/utils/format';
import { REPORT_TYPES } from '@/types';
import type { ReportDetail, ReportType } from '@/types';

const route = useRoute();
const router = useRouter();

const reportId = computed(() => String(route.params.id ?? ''));
const dictStore = useDictionaryStore();
const detail = ref<ReportDetail | null>(null);
const loading = ref(false);
const loadError = ref('');
const activeCategory = ref('all');

const editVisible = ref(false);
const saving = ref(false);
const editForm = reactive({
  reportName: '',
  hospitalName: '',
  reportType: '' as ReportType | '',
  examinationDate: '',
  remark: '',
  categoryId: '',
});

function asReportType(value: string | null | undefined): ReportType | '' {
  return value && (REPORT_TYPES as string[]).includes(value) ? (value as ReportType) : '';
}

const categories = computed(() => {
  const set = new Set<string>();
  for (const row of detail.value?.results ?? []) {
    set.add(row.categoryName ?? '未分类');
  }
  return ['all', ...Array.from(set)];
});

/** 报告所属分类下拉：显示「大分类 / 子分类」完整路径，避免只看到重名子类。 */
const categoryOptions = computed(() => {
  const cats = dictStore.categories;
  const byId = new Map(cats.map((c) => [c.id, c]));
  return cats
    .slice()
    .sort((a, b) => {
      const pa = a.parentId ? byId.get(a.parentId)?.name ?? '' : '';
      const pb = b.parentId ? byId.get(b.parentId)?.name ?? '' : '';
      return pa.localeCompare(pb, 'zh-CN') || a.sortOrder - b.sortOrder;
    })
    .map((c) => {
      const parent = c.parentId ? byId.get(c.parentId) : null;
      return { value: c.id, label: parent ? `${parent.name} / ${c.name}` : c.name };
    });
});

const filteredResults = computed(() => {
  const rows = detail.value?.results ?? [];
  if (activeCategory.value === 'all') return rows;
  return rows.filter((r) => (r.categoryName ?? '未分类') === activeCategory.value);
});

async function load(): Promise<void> {
  if (!reportId.value) return;
  loading.value = true;
  loadError.value = '';
  try {
    detail.value = await getReportDetail(reportId.value);
    activeCategory.value = 'all';
  } catch (err) {
    loadError.value = errorMessage(err);
  } finally {
    loading.value = false;
  }
}

function openEdit(): void {
  const report = detail.value?.report;
  if (!report) return;
  Object.assign(editForm, {
    reportName: report.reportName,
    hospitalName: report.hospitalName ?? '',
    reportType: asReportType(report.reportType),
    examinationDate: report.examinationDate ?? '',
    remark: report.remark ?? '',
    categoryId: report.categoryId ?? '',
  });
  editVisible.value = true;
}

async function saveEdit(): Promise<void> {
  if (!editForm.reportName.trim()) {
    notifyError(new Error('报告名称不能为空。'));
    return;
  }
  saving.value = true;
  try {
    await updateReport(reportId.value, {
      reportName: editForm.reportName.trim(),
      hospitalName: editForm.hospitalName || null,
      reportType: editForm.reportType || null,
      examinationDate: editForm.examinationDate || null,
      remark: editForm.remark || null,
    });
    await setReportCategory(reportId.value, editForm.categoryId || null);
    notifySuccess('报告信息已更新。');
    editVisible.value = false;
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

async function remove(): Promise<void> {
  const report = detail.value?.report;
  if (!report) return;
  try {
    await ElMessageBox.confirm(
      `将永久删除报告「${report.reportName}」及其检测结果与加密原始文件。`,
      '删除报告',
      { confirmButtonText: '删除', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  try {
    await deleteReport(report.id);
    notifySuccess('报告已删除。');
    await router.replace({ name: 'reports' });
  } catch (err) {
    notifyError(err);
  }
}

function rowClassName(context: { row: { abnormalStatus: string } }): string {
  const status = context.row.abnormalStatus;
  return status === 'high' || status === 'low' || status === 'abnormal' ? 'abnormal-row' : '';
}

onMounted(async () => {
  await dictStore.load(true).catch(() => undefined);
  await load();
});
watch(reportId, load);
</script>

<template>
  <div class="detail-page">
    <div class="page-head">
      <div>
        <el-button text size="small" @click="router.back()">
          <SvgIcon name="chevron-left" :size="14" style="margin-right: 4px" />返回
        </el-button>
        <h1 class="ht-page-title">{{ detail?.report.reportName ?? '报告详情' }}</h1>
        <p class="ht-page-desc">
          {{ detail?.member?.name ?? '—' }} ·
          {{ detail?.report.hospitalName || '医院未填写' }} ·
          {{ formatDate(detail?.report.examinationDate) }}
        </p>
      </div>
      <div class="head-actions">
        <el-button :disabled="!detail" @click="openEdit">编辑信息</el-button>
        <el-button type="danger" plain :disabled="!detail" @click="remove">删除报告</el-button>
      </div>
    </div>

    <div v-if="loadError" class="ht-card ht-card-pad error-card">{{ loadError }}</div>

    <SplitView v-else v-loading="loading" :initial="46" :min="28" :max="72" persist-key="detail">
      <template #left>
        <section class="ht-card left">
          <ReportPreview :report-id="reportId" />
        </section>
      </template>

      <template #right>
        <section class="right">
        <PanelCard title="报告信息">
          <div class="info-grid">
            <div class="info-item">
              <span class="k">所属成员</span>
              <span class="v">{{ detail?.member?.name ?? '—' }}</span>
            </div>
            <div class="info-item">
              <span class="k">检查类型</span>
              <span class="v">{{ detail?.report.reportType || '—' }}</span>
            </div>
            <div class="info-item">
              <span class="k">所属分类</span>
              <span class="v">{{ detail?.report.categoryName || '未分类' }}</span>
            </div>
            <div class="info-item">
              <span class="k">检查日期</span>
              <span class="v">{{ formatDate(detail?.report.examinationDate) }}</span>
            </div>
            <div class="info-item">
              <span class="k">导入时间</span>
              <span class="v">{{ formatDateTime(detail?.report.createdAt) }}</span>
            </div>
            <div class="info-item">
              <span class="k">原始文件</span>
              <span class="v">{{ detail?.file?.originalFilename ?? '—' }}</span>
            </div>
            <div class="info-item">
              <span class="k">文件大小</span>
              <span class="v">{{ formatFileSize(detail?.file?.fileSize) }}</span>
            </div>
            <div class="info-item">
              <span class="k">加密方式</span>
              <span class="v">{{ detail?.file?.encryptionVersion ?? '—' }}</span>
            </div>
            <div class="info-item">
              <span class="k">密文校验</span>
              <span class="v ht-mono" :title="detail?.file?.encryptedFileHash">
                {{ detail?.file?.encryptedFileHash?.slice(0, 18) ?? '—' }}…
              </span>
            </div>
          </div>
          <p v-if="detail?.report.remark" class="remark">备注：{{ detail?.report.remark }}</p>
        </PanelCard>

        <PanelCard title="检测结果" :subtitle="`共 ${detail?.summary.total ?? 0} 项检测`">
          <template #extra>
            <div class="summary">
              <span class="chip normal">正常 {{ detail?.summary.normal ?? 0 }}</span>
              <span class="chip abnormal">异常 {{ detail?.summary.abnormal ?? 0 }}</span>
              <span class="chip unknown">未判定 {{ detail?.summary.unknown ?? 0 }}</span>
            </div>
          </template>

          <div class="tabs">
            <button
              v-for="cat in categories"
              :key="cat"
              class="tab"
              :class="{ active: activeCategory === cat }"
              @click="activeCategory = cat"
            >
              {{ cat === 'all' ? '全部' : cat }}
            </button>
          </div>

          <el-table
            :data="filteredResults"
            size="small"
            max-height="470"
            empty-text="该报告暂无检测结果"
            :row-class-name="rowClassName"
          >
            <el-table-column label="检测项目" min-width="190">
              <template #default="{ row }">
                <div class="item">
                  <span>{{ row.itemName }}</span>
                  <span v-if="row.abbreviation" class="code">{{ row.abbreviation }}</span>
                </div>
                <div v-if="row.originalItemName !== row.itemName" class="origin">
                  报告原文：{{ row.originalItemName }}
                </div>
              </template>
            </el-table-column>
            <el-table-column label="结果" width="120">
              <template #default="{ row }">
                <span
                  class="ht-num result"
                  :class="{
                    'ht-abnormal-high': row.abnormalStatus === 'high',
                    'ht-abnormal-low': row.abnormalStatus === 'low',
                  }"
                >
                  {{ row.resultText }}
                </span>
              </template>
            </el-table-column>
            <el-table-column label="单位" width="92">
              <template #default="{ row }">{{ row.unit || '—' }}</template>
            </el-table-column>
            <el-table-column label="参考范围" width="130">
              <template #default="{ row }">
                <span class="ht-num">
                  {{
                    row.referenceText ||
                    (row.referenceMin !== null && row.referenceMax !== null
                      ? `${row.referenceMin} - ${row.referenceMax}`
                      : '—')
                  }}
                </span>
              </template>
            </el-table-column>
            <el-table-column label="判定" width="80" align="center">
              <template #default="{ row }">
                <AbnormalPill :status="row.abnormalStatus" />
              </template>
            </el-table-column>
            <el-table-column label="检查日期" width="110">
              <template #default="{ row }">{{ formatDate(row.testDate) }}</template>
            </el-table-column>
          </el-table>

          <p class="note">
            <SvgIcon name="info" :size="13" color="#8492A6" />
            异常标记仅依据报告给出的参考范围计算，不代表疾病诊断结论。
          </p>
        </PanelCard>
        </section>
      </template>
    </SplitView>

    <el-dialog v-model="editVisible" title="编辑报告信息" width="520px" destroy-on-close>
      <el-form label-width="88px">
        <el-form-item label="报告名称" required>
          <el-input v-model="editForm.reportName" maxlength="80" />
        </el-form-item>
        <el-form-item label="检查医院">
          <el-input v-model="editForm.hospitalName" maxlength="60" />
        </el-form-item>
        <el-form-item label="检查类型">
          <el-select v-model="editForm.reportType" placeholder="请选择检查类型" style="width: 100%">
            <el-option v-for="t in REPORT_TYPES" :key="t" :value="t" :label="t" />
          </el-select>
        </el-form-item>
        <el-form-item label="所属分类">
          <el-select
            v-model="editForm.categoryId"
            clearable
            filterable
            placeholder="未分类（可选大类或子分类）"
            style="width: 100%"
          >
            <el-option v-for="opt in categoryOptions" :key="opt.value" :value="opt.value" :label="opt.label" />
          </el-select>
        </el-form-item>
        <el-form-item label="检查日期">
          <el-date-picker
            v-model="editForm.examinationDate"
            type="datetime"
            format="YYYY-MM-DD HH:mm:ss"
            time-format="HH:mm:ss"
            value-format="YYYY-MM-DD HH:mm:ss"
            style="width: 100%"
          />
        </el-form-item>
        <el-form-item label="备注">
          <el-input v-model="editForm.remark" type="textarea" :rows="2" maxlength="200" show-word-limit />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="editVisible = false">取消</el-button>
        <el-button type="primary" :loading="saving" @click="saveEdit">保存</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.detail-page {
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
  display: flex;
  min-height: 420px;
  height: 100%;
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

.info-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px 18px;
}

.info-item {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.info-item .k {
  font-size: 11.5px;
  color: var(--ht-text-2);
}

.info-item .v {
  font-size: 12.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.remark {
  margin: 12px 0 0;
  font-size: 12.5px;
  color: var(--ht-text-3);
  background: var(--ht-surface-subtle);
  border-radius: 8px;
  padding: 8px 10px;
  line-height: 1.6;
}

.summary {
  display: flex;
  gap: 6px;
}

.chip {
  font-size: 11px;
  border-radius: 999px;
  padding: 2px 8px;
}

.chip.normal {
  background: var(--ht-normal-weak);
  color: var(--ht-normal);
}
.chip.abnormal {
  background: var(--ht-high-weak);
  color: var(--ht-high);
}
.chip.unknown {
  background: var(--ht-surface-muted);
  color: var(--ht-text-3);
}

.tabs {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  margin-bottom: 10px;
}

.tab {
  border: 1px solid var(--ht-border);
  background: var(--ht-card);
  color: var(--ht-text-3);
  font-size: 12px;
  border-radius: 999px;
  padding: 3px 11px;
  cursor: pointer;
  font-family: inherit;
}

.tab.active {
  background: var(--ht-primary-weak);
  border-color: var(--ht-accent-border);
  color: var(--ht-primary);
  font-weight: 500;
}

.item {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
}

.code {
  font-size: 10.5px;
  color: var(--ht-text-2);
  background: var(--ht-surface-muted);
  border-radius: 4px;
  padding: 0 4px;
}

.origin {
  font-size: 10.5px;
  color: var(--ht-text-4);
  margin-top: 2px;
}

.result {
  font-weight: 500;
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

:deep(.abnormal-row) {
  background: var(--ht-surface-accent);
}

</style>
