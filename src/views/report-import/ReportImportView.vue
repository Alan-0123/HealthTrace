<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { open } from '@tauri-apps/plugin-dialog';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import {
  deleteImportJob,
  getImportJobs,
  getOcrAvailability,
  importMedicalReport,
} from '@/api/import';
import { getPendingCandidates } from '@/api/review';
import { useSessionStore } from '@/stores/session';
import { loadReportType, saveReportType } from '@/composables/useReportTypeSync';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { errorMessage } from '@/api/invoke';
import { formatDateTime, importStatusLabel, statusTagType } from '@/utils/format';
import { REPORT_TYPES } from '@/types';
import type { ImportJobRow, ImportOutcome, ReportCandidate, ReportType } from '@/types';

const router = useRouter();
const session = useSessionStore();

const memberId = ref('');
const reportType = ref<ReportType>('检验报告');
const files = ref<string[]>([]);
const importing = ref(false);
const outcomes = ref<ImportOutcome[]>([]);
const jobs = ref<ImportJobRow[]>([]);
const pending = ref<ReportCandidate[]>([]);
const ocrAvailable = ref(true);
const progressText = ref('');

const canImport = computed(
  () => !!memberId.value && files.value.length > 0 && !importing.value,
);

function baseName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

async function pickFiles(): Promise<void> {
  try {
    const selected = await open({
      multiple: true,
      directory: false,
      title: '选择报告文件（PDF / JPG / PNG）',
      filters: [{ name: '报告文件', extensions: ['pdf', 'jpg', 'jpeg', 'png'] }],
    });
    if (!selected) return;
    const list = Array.isArray(selected) ? selected : [selected];
    const merged = new Set([...files.value, ...list]);
    files.value = Array.from(merged);
  } catch (err) {
    notifyError(err);
  }
}

function removeFile(path: string): void {
  files.value = files.value.filter((f) => f !== path);
}

async function startImport(): Promise<void> {
  if (!canImport.value) return;
  importing.value = true;
  outcomes.value = [];
  progressText.value = `正在识别 ${files.value.length} 个文件…（解析在后台线程执行，不影响其它页面操作）`;
  try {
    const result = await importMedicalReport(memberId.value, files.value, reportType.value);
    outcomes.value = result;
    const needReview = result.filter((r) => r.status === 'needs_review').length;
    const duplicated = result.filter((r) => r.status === 'duplicate').length;
    const failed = result.filter((r) => r.status === 'failed').length;
    notifySuccess(
      `导入完成：${needReview} 份待复核，${duplicated} 份重复跳过，${failed} 份失败。`,
    );
    files.value = [];
    await refresh();
  } catch (err) {
    notifyError(err);
  } finally {
    importing.value = false;
    progressText.value = '';
  }
}

async function refresh(): Promise<void> {
  try {
    const [jobList, pendingList] = await Promise.all([
      getImportJobs(session.currentMemberId || null),
      getPendingCandidates(memberId.value || null),
    ]);
    jobs.value = jobList;
    pending.value = pendingList;
  } catch (err) {
    notifyError(err);
  }
}

function goReview(candidateId: string | null): void {
  if (!candidateId) return;
  router.push({ name: 'report-review', params: { candidateId } });
}

async function removeJob(row: ImportJobRow): Promise<void> {
  try {
    await ElMessageBox.confirm(
      `删除导入记录「${row.sourceFilename}」？未复核的候选数据和加密原始文件会一并删除，已入库的报告不受影响。`,
      '删除导入记录',
      { confirmButtonText: '删除', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  try {
    await deleteImportJob(row.id);
    notifySuccess('导入记录已删除。');
    await refresh();
  } catch (err) {
    notifyError(err);
  }
}

onMounted(async () => {
  memberId.value = session.currentMemberId;
  // 检查类型与复核页共用同一份持久化偏好，进入页面即读取最新值。
  reportType.value = await loadReportType();
  try {
    ocrAvailable.value = await getOcrAvailability();
  } catch {
    ocrAvailable.value = false;
  }
  await refresh();
  // 从复核页返回时窗口重新聚焦，再次读取以同步那边的修改。
  window.addEventListener('focus', syncReportType);
});

onUnmounted(() => {
  window.removeEventListener('focus', syncReportType);
});

async function syncReportType(): Promise<void> {
  const latest = await loadReportType();
  if (latest !== reportType.value) reportType.value = latest;
}

watch(reportType, async (value) => {
  // 用户在此页改动时写回共享偏好，复核页会读到同一值。
  await saveReportType(value);
});

watch(
  () => session.currentMemberId,
  async (value) => {
    if (value) memberId.value = value;
    await refresh();
  },
);
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">报告导入</h1>
        <p class="ht-page-desc">
          文件在本机加密保存，识别结果先进入候选区，必须经人工复核确认后才会写入正式检测结果。
        </p>
      </div>
      <el-button :loading="importing" @click="refresh">
        <SvgIcon name="refresh" :size="15" style="margin-right: 6px" />刷新
      </el-button>
    </div>

    <div class="step-grid">
      <PanelCard title="第一步 · 选择成员与检查类型">
        <el-select v-model="memberId" placeholder="请选择报告所属成员" style="width: 100%" :disabled="importing">
          <el-option
            v-for="m in session.members"
            :key="m.id"
            :value="m.id"
            :label="`${m.name}（${m.reportCount} 份报告）`"
          />
        </el-select>
        <div class="type-field">
          <span class="ht-muted">检查类型</span>
          <el-select v-model="reportType" style="width: 100%" :disabled="importing">
            <el-option v-for="t in REPORT_TYPES" :key="t" :value="t" :label="t" />
          </el-select>
        </div>
        <p v-if="session.members.length === 0" class="warn">
          还没有家庭成员，请先到「家庭成员」页面新增建档对象。
        </p>
        <p v-else class="ht-muted" style="margin-top: 10px">
          报告将严格归属到所选成员；检查类型与复核页保持同步，任一页修改都会更新另一页。识别到的细分名称会保留在报告名称中。
        </p>
      </PanelCard>

      <PanelCard title="第二步 · 选择文件">
        <div class="drop-zone" @click="pickFiles">
          <SvgIcon name="upload" :size="22" color="#3478F6" />
          <div class="drop-title">点击选择报告文件</div>
          <div class="ht-muted">支持 PDF / JPG / JPEG / PNG，单文件不超过 64 MB</div>
        </div>
        <div v-if="files.length > 0" class="file-list">
          <div v-for="file in files" :key="file" class="file-row">
            <SvgIcon :name="file.toLowerCase().endsWith('.pdf') ? 'file' : 'archive'" :size="14" />
            <span class="file-name" :title="file">{{ baseName(file) }}</span>
            <el-button text size="small" :disabled="importing" @click="removeFile(file)">
              <SvgIcon name="close" :size="13" />
            </el-button>
          </div>
        </div>
      </PanelCard>

      <PanelCard title="第三步 · 开始识别">
        <div class="engine">
          <div class="engine-line">
            <span class="ht-muted">文本层提取</span>
            <span class="ok">可用（本地）</span>
          </div>
          <div class="engine-line">
            <span class="ht-muted">图片 / 扫描件 OCR</span>
            <span :class="ocrAvailable ? 'ok' : 'warn-text'">
              {{ ocrAvailable ? 'Windows 本地 OCR 可用' : '不可用，需手动录入' }}
            </span>
          </div>
          <div class="engine-line">
            <span class="ht-muted">网络请求</span>
            <span class="ok">无（完全离线）</span>
          </div>
        </div>
        <el-button
          type="primary"
          style="width: 100%; margin-top: 14px"
          :disabled="!canImport"
          :loading="importing"
          @click="startImport"
        >
          导入并识别（{{ files.length }} 个文件）
        </el-button>
        <p v-if="progressText" class="progress">{{ progressText }}</p>
        <p v-if="!ocrAvailable" class="warn">
          当前系统未安装 OCR 语言包，扫描件与图片将无法自动识别文字，可在复核页手动录入检测项目。
        </p>
      </PanelCard>
    </div>

    <PanelCard
      v-if="outcomes.length > 0"
      title="本次导入结果"
      subtitle="逐份文件的结果，未确认前不会产生正式报告"
    >
      <div class="outcomes">
        <div v-for="(item, index) in outcomes" :key="index" class="outcome" :class="item.status">
          <div class="outcome-main">
            <el-tag size="small" :type="statusTagType(item.status)" effect="light">
              {{ item.status === 'needs_review' ? '待复核' : item.status === 'duplicate' ? '重复跳过' : '失败' }}
            </el-tag>
            <span class="outcome-msg">{{ item.message }}</span>
          </div>
          <div class="outcome-side">
            <span class="ht-muted">{{ item.itemCount }} 个项目 · {{ item.engine }}</span>
            <el-button
              v-if="item.candidateId"
              text
              size="small"
              type="primary"
              @click="goReview(item.candidateId)"
            >
              去复核
            </el-button>
          </div>
        </div>
      </div>
    </PanelCard>

    <PanelCard v-if="pending.length > 0" title="待复核的识别结果" :subtitle="`共 ${pending.length} 份`">
      <el-table :data="pending" size="small">
        <el-table-column label="报告名称" min-width="200">
          <template #default="{ row }">
            <div class="cell-title">{{ row.reportName }}</div>
            <div class="cell-sub">{{ row.hospitalName || '医院未识别' }} · {{ row.rawTextExcerpt ? row.rawTextExcerpt.slice(0, 40) : '无原文' }}</div>
          </template>
        </el-table-column>
        <el-table-column label="成员" width="100">
          <template #default="{ row }">{{ row.memberName }}</template>
        </el-table-column>
        <el-table-column label="检查类型" width="100">
          <template #default="{ row }">{{ row.reportType || '—' }}</template>
        </el-table-column>
        <el-table-column label="识别引擎" width="130">
          <template #default="{ row }">{{ row.ocrEngine }}</template>
        </el-table-column>
        <el-table-column label="导入时间" width="150">
          <template #default="{ row }">{{ formatDateTime(row.createdAt) }}</template>
        </el-table-column>
        <el-table-column label="操作" width="100" fixed="right">
          <template #default="{ row }">
            <el-button text size="small" type="primary" @click="goReview(row.id)">复核</el-button>
          </template>
        </el-table-column>
      </el-table>
    </PanelCard>

    <PanelCard title="导入任务记录" subtitle="保留最近 30 条任务">
      <el-table :data="jobs" size="small" empty-text="暂无导入记录">
        <el-table-column label="文件" min-width="200" show-overflow-tooltip>
          <template #default="{ row }">{{ row.sourceFilename }}</template>
        </el-table-column>
        <el-table-column label="成员" width="100">
          <template #default="{ row }">{{ row.memberName }}</template>
        </el-table-column>
        <el-table-column label="状态" width="100">
          <template #default="{ row }">
            <el-tag size="small" :type="statusTagType(row.status)" effect="light">
              {{ importStatusLabel(row.status) }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column label="引擎" width="130">
          <template #default="{ row }">{{ row.engine }}</template>
        </el-table-column>
        <el-table-column label="时间" width="150">
          <template #default="{ row }">{{ formatDateTime(row.createdAt) }}</template>
        </el-table-column>
        <el-table-column label="说明" min-width="180" show-overflow-tooltip>
          <template #default="{ row }">{{ row.errorMessage || '—' }}</template>
        </el-table-column>
        <el-table-column label="操作" width="180" fixed="right">
          <template #default="{ row }">
            <el-button v-if="row.candidateId" text size="small" @click="goReview(row.candidateId)">
              复核
            </el-button>
            <el-button
              v-else-if="row.reportId"
              text
              size="small"
              @click="router.push({ name: 'report-detail', params: { id: row.reportId } })"
            >
              报告
            </el-button>
            <el-button text size="small" type="danger" @click="removeJob(row)">删除</el-button>
          </template>
        </el-table-column>
      </el-table>
    </PanelCard>
  </div>
</template>

<style scoped>
.type-field {
  margin-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12.5px;
}

.step-grid {
  display: grid;
  grid-template-columns: 1fr 1.2fr 1fr;
  gap: 16px;
  margin-bottom: 16px;
}

.drop-zone {
  border: 1px dashed var(--ht-border-strong);
  border-radius: 10px;
  padding: 22px 16px;
  text-align: center;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease;
  background: var(--ht-surface-accent);
}

.drop-zone:hover {
  border-color: var(--ht-primary);
  background: var(--ht-primary-weak);
}

.drop-title {
  font-size: 13.5px;
  margin: 8px 0 4px;
  color: var(--ht-text);
}

.file-list {
  margin-top: 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 150px;
  overflow-y: auto;
}

.file-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border: 1px solid var(--ht-border);
  border-radius: 7px;
  font-size: 12px;
  background: var(--ht-card);
}

.file-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.engine {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.engine-line {
  display: flex;
  justify-content: space-between;
  font-size: 12.5px;
}

.ok {
  color: var(--ht-normal);
}

.warn-text {
  color: var(--ht-high);
}

.warn {
  margin-top: 10px;
  font-size: 12px;
  color: #9a5a1f;
  background: var(--ht-high-weak);
  padding: 8px 10px;
  border-radius: 8px;
  line-height: 1.6;
}

.progress {
  margin: 10px 0 0;
  font-size: 12px;
  color: var(--ht-primary);
  line-height: 1.6;
}

.outcomes {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.outcome {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px;
  border: 1px solid var(--ht-border);
  border-radius: 9px;
}

.outcome-main {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.outcome-msg {
  font-size: 12.5px;
  color: var(--ht-text-3);
}

.outcome-side {
  display: flex;
  align-items: center;
  gap: 10px;
  flex: none;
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

</style>
