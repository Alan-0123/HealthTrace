<script setup lang="ts">
import { onMounted, reactive, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { save } from '@tauri-apps/plugin-dialog';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import {
  deleteReport,
  exportExamDetails,
  getExamExportPayload,
  getReportFilterOptions,
  getReportList,
  updateReport,
} from '@/api/report';
import { useSessionStore } from '@/stores/session';
import { dataVersion } from '@/utils/dataRefresh';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { exportExamFile } from '@/utils/exportFile';
import { formatDate, formatDateTime, importStatusLabel, statusTagType } from '@/utils/format';
import { REPORT_TYPES } from '@/types';
import type {
  ExamDetailExportQuery,
  ExportContent,
  ExportFormat,
  MedicalReport,
  ReportFilterOptions,
  ReportType,
} from '@/types';

const router = useRouter();
const route = useRoute();
const session = useSessionStore();

const loading = ref(false);
const exporting = ref(false);
const filtersCollapsed = ref(false);
const exportContent = ref<ExportContent>('details');
const exportFormat = ref<ExportFormat>('csv');
const exportDialogVisible = ref(false);
const rows = ref<MedicalReport[]>([]);
const total = ref(0);
const options = ref<ReportFilterOptions>({ hospitals: [], reportTypes: [] });

const query = reactive({
  keyword: '',
  hospitalName: '',
  reportType: '' as ReportType | '',
  dateRange: [] as string[],
  abnormalOnly: null as boolean | null,
  page: 1,
  pageSize: 20,
});

const editVisible = ref(false);
const editSaving = ref(false);
const editForm = reactive({
  id: '',
  reportName: '',
  hospitalName: '',
  reportType: '' as ReportType | '',
  examinationDate: '',
  remark: '',
});

function asReportType(value: string | null | undefined): ReportType | '' {
  return value && (REPORT_TYPES as string[]).includes(value) ? (value as ReportType) : '';
}

async function load(): Promise<void> {
  loading.value = true;
  try {
    const result = await getReportList({
      memberId: session.currentMemberId || null,
      keyword: query.keyword || null,
      hospitalName: query.hospitalName || null,
      reportType: query.reportType || null,
      dateFrom: query.dateRange?.[0] || null,
      dateTo: query.dateRange?.[1] || null,
      abnormalOnly: query.abnormalOnly,
      page: query.page,
      pageSize: query.pageSize,
    });
    rows.value = result.items;
    total.value = result.total;
  } catch (err) {
    notifyError(err);
  } finally {
    loading.value = false;
  }
}

async function loadOptions(): Promise<void> {
  try {
    options.value = await getReportFilterOptions(session.currentMemberId || null);
  } catch {
    options.value = { hospitals: [], reportTypes: [] };
  }
}

function search(): void {
  query.page = 1;
  load();
}

function resetFilters(): void {
  query.keyword = '';
  query.hospitalName = '';
  query.reportType = '';
  query.dateRange = [];
  query.abnormalOnly = null;
  query.page = 1;
  load();
}

function openDetail(row: MedicalReport): void {
  router.push({ name: 'report-detail', params: { id: row.id } });
}

function openEdit(row: MedicalReport): void {
  Object.assign(editForm, {
    id: row.id,
    reportName: row.reportName,
    hospitalName: row.hospitalName ?? '',
    reportType: asReportType(row.reportType),
    examinationDate: row.examinationDate ?? '',
    remark: row.remark ?? '',
  });
  editVisible.value = true;
}

async function saveEdit(): Promise<void> {
  if (!editForm.reportName.trim()) {
    notifyError(new Error('报告名称不能为空。'));
    return;
  }
  editSaving.value = true;
  try {
    await updateReport(editForm.id, {
      reportName: editForm.reportName.trim(),
      hospitalName: editForm.hospitalName || null,
      reportType: editForm.reportType || null,
      examinationDate: editForm.examinationDate || null,
      remark: editForm.remark || null,
    });
    notifySuccess('报告信息已更新。');
    editVisible.value = false;
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    editSaving.value = false;
  }
}

/** 按当前筛选条件导出：内容可选明细/项目列表，格式可选 CSV/PDF/PNG/JPG。 */
async function exportDetails(): Promise<void> {
  exporting.value = true;
  try {
    const exportQuery: ExamDetailExportQuery = {
      memberId: session.currentMemberId || null,
      dateFrom: query.dateRange?.[0] || null,
      dateTo: query.dateRange?.[1] || null,
      reportType: query.reportType || null,
      content: exportContent.value,
    };
    const prefix = exportContent.value === 'details' ? '检查明细' : '做过的项目';
    const date = new Date().toISOString().slice(0, 10);
    const filterName: Record<ExportFormat, string> = {
      csv: 'CSV 文件',
      pdf: 'PDF 文件',
      png: 'PNG 图片',
      jpg: 'JPG 图片',
    };
    const target = await save({
      title: '选择导出文件保存位置',
      defaultPath: `${prefix}_${date}.${exportFormat.value}`,
      filters: [{ name: filterName[exportFormat.value], extensions: [exportFormat.value] }],
    });
    if (!target) return;

    if (exportFormat.value === 'csv') {
      const count = await exportExamDetails(exportQuery, target);
      notifySuccess(`已导出 ${count} 行数据。`);
      return;
    }
    const payload = await getExamExportPayload(exportQuery);
    const pages = await exportExamFile(payload, exportFormat.value, target);
    const suffix = pages > 1 ? `，共 ${pages} 个文件/页` : '';
    notifySuccess(`已导出 ${payload.rows.length} 行数据${suffix}。`);
  } catch (err) {
    notifyError(err);
  } finally {
    exporting.value = false;
  }
}

/** 弹窗确认后先关闭自身，再进入系统保存文件对话框。 */
async function confirmExport(): Promise<void> {
  exportDialogVisible.value = false;
  await exportDetails();
}

async function remove(row: MedicalReport): Promise<void> {
  try {
    await ElMessageBox.confirm(
      `将永久删除报告「${row.reportName}」及其 ${row.itemCount} 条检测结果和加密原始文件，操作不可撤销。`,
      '删除报告',
      { confirmButtonText: '删除', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  try {
    await deleteReport(row.id);
    notifySuccess('报告已删除。');
    await load();
  } catch (err) {
    notifyError(err);
  }
}

function handlePage(page: number): void {
  query.page = page;
  load();
}

function handleSize(size: number): void {
  query.pageSize = size;
  query.page = 1;
  load();
}

onMounted(async () => {
  const q = route.query.q;
  if (typeof q === 'string' && q.trim()) query.keyword = q.trim();
  await Promise.all([load(), loadOptions()]);
});

watch(
  () => session.currentMemberId,
  async () => {
    query.page = 1;
    await Promise.all([load(), loadOptions()]);
  },
);

watch(dataVersion, () => {
  if (session.unlocked) void load();
});

watch(
  () => route.query.q,
  (value) => {
    if (typeof value === 'string') {
      query.keyword = value;
      search();
    }
  },
);
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">报告管理</h1>
        <p class="ht-page-desc">
          当前范围：{{ session.scopeLabel }} · 共 {{ total }} 份报告（仅展示已完成复核入库的记录）
        </p>
      </div>
      <el-button type="primary" @click="router.push({ name: 'import' })">
        <SvgIcon name="upload" :size="15" style="margin-right: 6px" />导入报告
      </el-button>
    </div>

    <PanelCard title="筛选条件" dense>
      <div class="filter-grid">
        <div class="filter-field">
          <label class="filter-label">报告名称</label>
          <div class="filter-control">
            <el-input
              v-model="query.keyword"
              placeholder="名称 / 医院 / 成员"
              clearable
              style="width: 100%"
              @keyup.enter="search"
            />
          </div>
        </div>
        <div class="filter-field">
          <label class="filter-label">检查医院</label>
          <div class="filter-control">
            <el-select v-model="query.hospitalName" placeholder="全部医院" clearable style="width: 100%">
              <el-option v-for="h in options.hospitals" :key="h" :value="h" :label="h" />
            </el-select>
          </div>
        </div>
        <div class="filter-field">
          <label class="filter-label">检查类型</label>
          <div class="filter-control">
            <el-select v-model="query.reportType" placeholder="全部类型" clearable style="width: 100%">
              <el-option v-for="t in REPORT_TYPES" :key="t" :value="t" :label="t" />
            </el-select>
          </div>
        </div>
        <div
          v-show="!filtersCollapsed"
          class="filter-field field--abnormal"
          :class="{ 'field--collapsed': filtersCollapsed }"
        >
          <label class="filter-label">异常范围</label>
          <div class="filter-control">
            <el-select v-model="query.abnormalOnly" style="width: 100%" aria-label="异常范围">
              <el-option :value="null" label="全部" />
              <el-option :value="true" label="是" />
              <el-option :value="false" label="否" />
            </el-select>
          </div>
        </div>
        <div
          v-show="!filtersCollapsed"
          class="filter-field field--date"
          :class="{ 'field--collapsed': filtersCollapsed }"
        >
          <label class="filter-label">检查日期</label>
          <div class="filter-control">
            <el-date-picker
              v-model="query.dateRange"
              type="daterange"
              value-format="YYYY-MM-DD"
              start-placeholder="开始日期"
              end-placeholder="结束日期"
              style="width: 100%"
            />
          </div>
        </div>
        <div
          class="filter-actions"
          :class="filtersCollapsed ? 'actions--collapsed' : 'actions--expanded'"
        >
          <el-button type="primary" @click="search">查询</el-button>
          <el-button @click="resetFilters">重置</el-button>
          <el-button @click="exportDialogVisible = true">
            <SvgIcon name="download" :size="15" style="margin-right: 6px" />导出
          </el-button>
          <button
            type="button"
            class="filter-collapse"
            :title="filtersCollapsed ? '展开筛选条件' : '收起筛选条件'"
            @click="filtersCollapsed = !filtersCollapsed"
          >
            <SvgIcon
              name="chevron-down"
              :size="13"
              class="collapse-icon"
              :class="{ flipped: !filtersCollapsed }"
            />
            {{ filtersCollapsed ? '展开' : '收起' }}
          </button>
        </div>
      </div>
    </PanelCard>

    <PanelCard title="报告列表" dense>
      <el-table
        v-loading="loading"
        :data="rows"
        size="default"
        empty-text="没有符合条件的报告"
        @row-dblclick="openDetail"
      >
        <el-table-column label="报告名称" show-overflow-tooltip min-width="230">
          <template #default="{ row }">
            <div class="cell-title" >{{ row.reportName }}</div>
            <div class="cell-sub">{{ row.fileType === 'pdf' ? 'PDF 报告' : '图片报告' }}</div>
          </template>
        </el-table-column>
        <el-table-column label="所属成员" width="110">
          <template #default="{ row }">{{ row.memberName }}</template>
        </el-table-column>
        <el-table-column label="医院" min-width="160" show-overflow-tooltip>
          <template #default="{ row }">{{ row.hospitalName || '—' }}</template>
        </el-table-column>
        <el-table-column label="检查类型" width="110">
          <template #default="{ row }">{{ row.reportType || '—' }}</template>
        </el-table-column>
        <el-table-column label="检查日期" width="165">
          <template #default="{ row }">{{ formatDate(row.examinationDate) }}</template>
        </el-table-column>
        <el-table-column label="项目" width="70" align="center">
          <template #default="{ row }">
            <span class="ht-num">{{ row.itemCount }}</span>
          </template>
        </el-table-column>
        <el-table-column label="异常" width="70" align="center">
          <template #default="{ row }">
            <span class="ht-num" :class="row.abnormalCount > 0 ? 'ht-abnormal-high' : ''">
              {{ row.abnormalCount }}
            </span>
          </template>
        </el-table-column>
        <el-table-column label="状态" width="100">
          <template #default="{ row }">
            <el-tag size="small" :type="statusTagType(row.importStatus)" effect="light">
              {{ importStatusLabel(row.importStatus) }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column label="导入时间" width="150">
          <template #default="{ row }">{{ formatDateTime(row.createdAt) }}</template>
        </el-table-column>
        <el-table-column label="操作" width="210" fixed="right">
          <template #default="{ row }">
            <el-button text size="small" @click="openDetail(row)">查看</el-button>
            <el-button text size="small" @click="openEdit(row)">编辑</el-button>
            <el-button text size="small" type="danger" @click="remove(row)">删除</el-button>
          </template>
        </el-table-column>
      </el-table>

      <div class="pager">
        <el-pagination
          background
          layout="total, prev, pager, next, sizes"
          :total="total"
          :current-page="query.page"
          :page-size="query.pageSize"
          :page-sizes="[10, 20, 50, 100]"
          @current-change="handlePage"
          @size-change="handleSize"
        />
      </div>
    </PanelCard>

    <el-dialog v-model="exportDialogVisible" title="导出检查明细" width="420px" destroy-on-close>
      <el-form label-width="88px">
        <el-form-item label="导出内容">
          <el-select v-model="exportContent" style="width: 100%">
            <el-option value="details" label="明细数据" />
            <el-option value="items" label="做过的项目" />
          </el-select>
        </el-form-item>
        <el-form-item label="导出格式">
          <el-select v-model="exportFormat" style="width: 100%">
            <el-option value="csv" label="CSV" />
            <el-option value="pdf" label="PDF" />
            <el-option value="png" label="PNG" />
            <el-option value="jpg" label="JPG" />
          </el-select>
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="exportDialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="exporting" @click="confirmExport">确认导出</el-button>
      </template>
    </el-dialog>

    <el-dialog v-model="editVisible" title="编辑报告信息" width="520px" destroy-on-close>
      <el-form label-width="88px">
        <el-form-item label="报告名称" required>
          <el-input v-model="editForm.reportName" maxlength="80" />
        </el-form-item>
        <el-form-item label="检查医院">
          <el-input v-model="editForm.hospitalName" maxlength="60" placeholder="如：市第一人民医院" />
        </el-form-item>
        <el-form-item label="检查类型">
          <el-select v-model="editForm.reportType" placeholder="请选择检查类型" style="width: 100%">
            <el-option v-for="t in REPORT_TYPES" :key="t" :value="t" :label="t" />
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
        <el-button type="primary" :loading="editSaving" @click="saveEdit">保存</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.filter-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr)) minmax(264px, 1fr);
  gap: 12px 18px;
  align-items: center;
  padding: 4px 0 2px;
}

.filter-field {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

/* 展开：异常范围在第 1 行末尾，检查日期在第 2 行；收起时两者归入第 2 行并隐藏 */
.field--abnormal {
  grid-row: 1;
  grid-column: 4;
}

.field--date {
  grid-row: 2;
  grid-column: 1 / span 3;
}

.field--abnormal.field--collapsed {
  grid-row: 2;
  grid-column: 1;
}

.field--date.field--collapsed {
  grid-row: 2;
  grid-column: 2 / span 2;
}

.filter-label {
  flex: none;
  width: 58px;
  font-size: 12.5px;
  color: var(--ht-text-2);
  text-align: right;
  white-space: nowrap;
}

.filter-control {
  flex: 1;
  width: 100%;
  min-width: 0;
}

.actions--expanded {
  grid-row: 2;
  grid-column: 4;
}

.actions--collapsed {
  grid-row: 1;
  grid-column: 4;
}

.filter-actions {
  display: flex;
  justify-content: flex-end;
  align-items: center;
  gap: 7px;
}

.filter-collapse {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 4px 2px;
  border: 0;
  background: transparent;
  color: var(--ht-primary);
  font-size: 12.5px;
  cursor: pointer;
}

.filter-collapse:hover {
  opacity: 0.8;
}

.collapse-icon {
  transition: transform 0.2s ease;
}

.collapse-icon.flipped {
  transform: rotate(180deg);
}


.cell-title {
  font-size: 13px;
  font-weight: 500;
}

.cell-sub {
  font-size: 11.5px;
  color: var(--ht-text-2);
  margin-top: 2px;
}

.pager {
  display: flex;
  justify-content: flex-end;
  padding-top: 14px;
}
</style>
