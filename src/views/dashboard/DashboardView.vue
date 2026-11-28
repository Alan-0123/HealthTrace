<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import VChart from 'vue-echarts';
import '@/utils/echarts';
import { chartAxisColors, chartColors, chartTextStyle } from '@/utils/echarts';
import StatCard from '@/components/StatCard.vue';
import PanelCard from '@/components/PanelCard.vue';
import AbnormalPill from '@/components/AbnormalPill.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import { getDashboardSummary } from '@/api/statistics';
import { useSessionStore } from '@/stores/session';
import { dataVersion } from '@/utils/dataRefresh';
import { notifyError } from '@/utils/feedback';
import { formatDate, formatDateTime } from '@/utils/format';
import type { DashboardSummary } from '@/types';
import type { EChartsOption } from 'echarts';

const router = useRouter();
const session = useSessionStore();

const data = ref<DashboardSummary | null>(null);
const loading = ref(false);
const lastLoadedAt = ref(0);

const trendOption = computed<EChartsOption>(() => {
  const points = data.value?.monthlyTrend ?? [];
  return {
    textStyle: chartTextStyle(),
    grid: { left: 8, right: 12, top: 24, bottom: 4, containLabel: true },
    tooltip: { trigger: 'axis', borderWidth: 0 },
    xAxis: {
      type: 'category',
      data: points.map((p) => p.month.slice(2)),
      axisTick: { show: false },
      axisLine: { lineStyle: { color: chartAxisColors().axisLine } },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
    },
    yAxis: {
      type: 'value',
      minInterval: 1,
      splitLine: { lineStyle: { color: chartAxisColors().splitLine } },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 26,
        itemStyle: { color: '#3478F6', borderRadius: [4, 4, 0, 0] },
        data: points.map((p) => p.count),
      },
    ],
  };
});

const typeOption = computed<EChartsOption>(() => {
  const items = data.value?.typeDistribution ?? [];
  return {
    textStyle: chartTextStyle(),
    color: chartColors(),
    tooltip: { trigger: 'item', borderWidth: 0 },
    legend: {
      orient: 'vertical',
      right: 4,
      top: 'center',
      itemWidth: 8,
      itemHeight: 8,
      icon: 'circle',
      textStyle: { fontSize: 11.5, color: chartAxisColors().label },
    },
    series: [
      {
        type: 'pie',
        radius: ['52%', '74%'],
        center: ['36%', '50%'],
        avoidLabelOverlap: true,
        label: { show: false },
        itemStyle: { borderWidth: 2, borderColor: chartAxisColors().surface },
        data: items.map((i) => ({ name: i.name, value: i.value })),
      },
    ],
  };
});

async function load(): Promise<void> {
  loading.value = true;
  try {
    data.value = await getDashboardSummary(session.currentMemberId || null);
    lastLoadedAt.value = Date.now();
  } catch (err) {
    notifyError(err);
  } finally {
    loading.value = false;
  }
}

onMounted(load);
watch(() => session.currentMemberId, load);
watch(dataVersion, () => {
  if (session.unlocked) void load();
});

function openReport(id: string): void {
  router.push({ name: 'report-detail', params: { id } });
}

function onRowClick(row: { id: string }): void {
  openReport(row.id);
}
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">健康概览</h1>
        <p class="ht-page-desc">
          当前视图：{{ data?.scopeLabel ?? session.scopeLabel }} ·
          {{
            session.currentMemberId
              ? '数据仅统计该成员，成员之间不串联'
              : '全家庭视图仅汇总数量，不混合计算个人指标趋势'
          }}
        </p>
      </div>
      <el-button :loading="loading" @click="load">
        <SvgIcon name="refresh" :size="15" style="margin-right: 6px" />刷新
      </el-button>
    </div>

    <div class="stats">
      <StatCard label="家庭成员" :value="data?.memberCount ?? 0" icon="users" hint="独立建档对象" />
      <StatCard
        label="检测报告"
        :value="data?.reportCount ?? 0"
        icon="file"
        hint="已入库的正式报告"
      />
      <StatCard
        label="本月新增"
        :value="data?.monthReportCount ?? 0"
        icon="calendar"
        tone="neutral"
        hint="按导入时间统计"
      />
      <StatCard
        label="异常报告"
        :value="data?.abnormalReportCount ?? 0"
        icon="alert"
        tone="high"
        hint="含至少一项超出参考范围"
      />
      <StatCard
        label="待复核"
        :value="data?.pendingReviewCount ?? 0"
        icon="upload"
        tone="low"
        hint="尚未确认的识别结果"
      />
    </div>

    <div class="grid-2">
      <PanelCard title="近 12 个月检测趋势" subtitle="按检查日期归集的报告数量">
        <div v-if="(data?.monthlyTrend?.length ?? 0) > 0" class="chart">
          <VChart :option="trendOption" autoresize />
        </div>
        <div v-else class="ht-empty">暂无检测记录，导入第一份报告后即可看到趋势。</div>
      </PanelCard>

      <PanelCard title="报告类型分布" subtitle="按报告类型统计">
        <div v-if="(data?.typeDistribution?.length ?? 0) > 0" class="chart">
          <VChart :option="typeOption" autoresize />
        </div>
        <div v-else class="ht-empty">暂无数据。</div>
      </PanelCard>
    </div>

    <div class="grid-2">
      <PanelCard title="最近导入的报告">
        <template #extra>
          <el-button text size="small" @click="router.push({ name: 'reports' })">全部报告</el-button>
        </template>
        <el-table
          v-if="(data?.recentReports?.length ?? 0) > 0"
          :data="data?.recentReports ?? []"
          size="small"
          :show-header="true"
          @row-click="onRowClick"
        >
          <el-table-column label="报告名称" min-width="180">
            <template #default="{ row }">
              <div class="cell-title">{{ row.reportName }}</div>
              <div class="cell-sub">{{ row.memberName }} · {{ formatDate(row.examinationDate) }}</div>
            </template>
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
          <el-table-column label="医院" min-width="130" show-overflow-tooltip>
            <template #default="{ row }">{{ row.hospitalName || '—' }}</template>
          </el-table-column>
        </el-table>
        <div v-else class="ht-empty">
          <p style="margin: 0 0 12px">还没有导入任何报告。</p>
          <el-button type="primary" size="small" @click="router.push({ name: 'import' })">
            去导入
          </el-button>
        </div>
      </PanelCard>

      <PanelCard title="异常指标提醒" subtitle="依据报告参考范围判定，不作疾病诊断">
        <div v-if="(data?.abnormalAlerts?.length ?? 0) > 0" class="alerts">
          <div
            v-for="item in data?.abnormalAlerts ?? []"
            :key="item.id"
            class="alert-row"
            @click="openReport(item.reportId)"
          >
            <div class="alert-main">
              <span class="alert-name">{{ item.itemName }}</span>
              <AbnormalPill :status="item.abnormalStatus" />
            </div>
            <div class="alert-meta">
              <span class="ht-num">{{ item.resultText }} {{ item.unit ?? '' }}</span>
              <span v-if="item.referenceText" class="ht-muted">参考 {{ item.referenceText }}</span>
              <span class="ht-muted">{{ item.memberName }} · {{ formatDate(item.testDate) }}</span>
            </div>
          </div>
        </div>
        <div v-else class="ht-empty">暂无异常指标记录。</div>
      </PanelCard>
    </div>

    <div class="grid-3">
      <PanelCard title="近期体检提醒">
        <template #extra>
          <el-button text size="small" @click="router.push({ name: 'archive' })">健康档案</el-button>
        </template>
        <div v-if="(data?.reminders?.length ?? 0) > 0" class="reminders">
          <div v-for="r in data?.reminders ?? []" :key="r.id" class="reminder">
            <SvgIcon name="clock" :size="15" color="#3478F6" />
            <div>
              <div class="reminder-title">{{ r.title }}</div>
              <div class="ht-muted">{{ formatDate(r.remindDate) }}</div>
            </div>
          </div>
        </div>
        <div v-else class="ht-empty">暂无提醒，可在健康档案中新增体检提醒。</div>
      </PanelCard>

      <PanelCard title="数据备份状态">
        <div class="backup-body">
          <div class="backup-line">
            <span class="ht-muted">最近备份</span>
            <span>{{ data?.backup?.lastBackupAt || '尚未备份' }}</span>
          </div>
          <div class="backup-line">
            <span class="ht-muted">备份数量</span>
            <span class="ht-num">{{ data?.backup?.count ?? 0 }}</span>
          </div>
          <div class="backup-line">
            <span class="ht-muted">备份目录</span>
            <span class="ht-mono" :title="data?.backup?.backupDir">{{ data?.backup?.backupDir }}</span>
          </div>
          <el-button size="small" style="margin-top: 10px" @click="router.push({ name: 'backup' })">
            管理备份
          </el-button>
        </div>
      </PanelCard>

      <PanelCard title="快捷操作">
        <div class="quick">
          <button class="quick-item" @click="router.push({ name: 'import' })">
            <SvgIcon name="upload" :size="17" />
            <span>导入报告</span>
          </button>
          <button class="quick-item" @click="router.push({ name: 'members' })">
            <SvgIcon name="users" :size="17" />
            <span>家庭成员</span>
          </button>
          <button class="quick-item" @click="router.push({ name: 'statistics' })">
            <SvgIcon name="chart" :size="17" />
            <span>指标趋势</span>
          </button>
          <button class="quick-item" @click="router.push({ name: 'abnormal' })">
            <SvgIcon name="alert" :size="17" />
            <span>异常追踪</span>
          </button>
        </div>
      </PanelCard>
    </div>

    <div class="footnote">
      数据更新时间：{{ lastLoadedAt ? formatDateTime(lastLoadedAt) : '—' }} · 本系统仅做数据归档与趋势展示，不提供医学诊断。
    </div>
  </div>
</template>

<style scoped>
.stats {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 14px;
  margin-bottom: 16px;
}

.grid-2 {
  display: grid;
  grid-template-columns: 1.25fr 1fr;
  gap: 16px;
  margin-bottom: 16px;
}

.grid-3 {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 16px;
}

.chart {
  height: 236px;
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

.alerts {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 250px;
  overflow-y: auto;
}

.alert-row {
  padding: 9px 11px;
  border: 1px solid var(--ht-border);
  border-radius: 9px;
  cursor: pointer;
  transition: background 0.15s ease;
}

.alert-row:hover {
  background: #f8fbff;
}

.alert-main {
  display: flex;
  align-items: center;
  gap: 8px;
}

.alert-name {
  font-size: 13px;
  font-weight: 500;
}

.alert-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  margin-top: 5px;
  font-size: 12px;
  color: var(--ht-text-3);
}

.reminders {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.reminder {
  display: flex;
  gap: 9px;
  align-items: flex-start;
}

.reminder-title {
  font-size: 13px;
}

.backup-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.backup-line {
  display: flex;
  justify-content: space-between;
  gap: 10px;
  font-size: 12.5px;
}

.backup-line .ht-mono {
  max-width: 60%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.quick {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

.quick-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 8px;
  padding: 12px 13px;
  border: 1px solid var(--ht-border);
  border-radius: 10px;
  background: var(--ht-surface-accent);
  color: var(--ht-text);
  font-size: 12.5px;
  cursor: pointer;
  transition: border-color 0.15s ease, color 0.15s ease;
  font-family: inherit;
}

.quick-item:hover {
  border-color: #bcd3fb;
  color: var(--ht-primary);
}

.footnote {
  margin-top: 18px;
  font-size: 11.5px;
  color: var(--ht-text-4);
  text-align: center;
}

</style>
