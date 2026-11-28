<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import PanelCard from '@/components/PanelCard.vue';
import TrendChart from '@/components/TrendChart.vue';
import AbnormalPill from '@/components/AbnormalPill.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import { getAbnormalDetail, getAbnormalList, getIndicatorOptions } from '@/api/statistics';
import { useSessionStore } from '@/stores/session';
import { dataVersion } from '@/utils/dataRefresh';
import { notifyError } from '@/utils/feedback';
import { formatDate } from '@/utils/format';
import type { AbnormalityDetail, AbnormalRow, IndicatorOption, TrendSeries } from '@/types';

const router = useRouter();
const session = useSessionStore();

const rows = ref<AbnormalRow[]>([]);
const total = ref(0);
const loading = ref(false);
const indicators = ref<IndicatorOption[]>([]);

const query = reactive({
  itemKey: '',
  dateRange: [] as string[],
  page: 1,
  pageSize: 20,
});

const drawerVisible = ref(false);
const detail = ref<AbnormalityDetail | null>(null);
const detailLoading = ref(false);

const historySeries = computed<TrendSeries | null>(() => {
  if (!detail.value) return null;
  const points = detail.value.history;
  const units = Array.from(new Set(points.map((p) => p.unit ?? '—')));
  return {
    itemId: detail.value.row.itemId ?? `orig:${detail.value.row.itemName}`,
    itemName: detail.value.row.itemName,
    unit: detail.value.row.unit ?? units[0] ?? '—',
    availableUnits: units,
    points: points.filter((p) => (p.unit ?? '—') === (detail.value?.row.unit ?? units[0])),
    mixedUnitNote: units.length > 1 ? `历史上出现过 ${units.length} 种单位，此处仅展示与当前记录相同的单位。` : null,
  };
});

async function load(): Promise<void> {
  loading.value = true;
  try {
    const result = await getAbnormalList({
      memberId: session.currentMemberId || null,
      itemKey: query.itemKey || null,
      dateFrom: query.dateRange?.[0] || null,
      dateTo: query.dateRange?.[1] || null,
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

async function loadIndicators(): Promise<void> {
  if (!session.currentMemberId) {
    indicators.value = [];
    query.itemKey = '';
    return;
  }
  try {
    indicators.value = await getIndicatorOptions(session.currentMemberId);
  } catch {
    indicators.value = [];
  }
}

async function openDetail(row: AbnormalRow): Promise<void> {
  drawerVisible.value = true;
  detailLoading.value = true;
  detail.value = null;
  try {
    detail.value = await getAbnormalDetail(row.id);
  } catch (err) {
    notifyError(err);
  } finally {
    detailLoading.value = false;
  }
}

function openReport(reportId: string): void {
  drawerVisible.value = false;
  router.push({ name: 'report-detail', params: { id: reportId } });
}

function handlePage(page: number): void {
  query.page = page;
  load();
}

onMounted(async () => {
  await loadIndicators();
  await load();
});

watch(
  () => session.currentMemberId,
  async () => {
    query.page = 1;
    await loadIndicators();
    await load();
  },
);

watch(dataVersion, () => {
  if (session.unlocked) void load();
});
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">异常指标追踪</h1>
        <p class="ht-page-desc">
          集中查看超出参考范围的检测结果，点击任意记录可查看该指标的历史变化。仅作数据提示，不构成诊断。
        </p>
      </div>
      <div class="scope-note">
        <SvgIcon name="users" :size="14" color="#8492A6" />当前范围：{{ session.scopeLabel }}
      </div>
    </div>

    <PanelCard title="筛选" dense>
      <div class="filters">
        <el-select
          v-model="query.itemKey"
          placeholder="全部检测项目"
          clearable
          filterable
          style="width: 240px"
          :disabled="!session.currentMemberId"
        >
          <el-option
            v-for="item in indicators"
            :key="item.itemId"
            :value="item.itemId"
            :label="item.itemName"
          />
        </el-select>
        <el-date-picker
          v-model="query.dateRange"
          type="daterange"
          value-format="YYYY-MM-DD"
          start-placeholder="开始日期"
          end-placeholder="结束日期"
          style="width: 250px"
        />
        <el-button type="primary" @click="query.page = 1; load()">查询</el-button>
        <el-button @click="query.itemKey = ''; query.dateRange = []; query.page = 1; load()">重置</el-button>
        <span class="ht-muted" style="margin-left: auto">共 {{ total }} 条异常记录</span>
      </div>
    </PanelCard>

    <PanelCard title="异常记录">
      <el-table
        v-loading="loading"
        :data="rows"
        size="default"
        empty-text="没有异常记录，保持关注即可"
        @row-click="openDetail"
      >
        <el-table-column label="成员" width="100">
          <template #default="{ row }">{{ row.memberName }}</template>
        </el-table-column>
        <el-table-column label="检测项目" min-width="170">
          <template #default="{ row }">{{ row.itemName }}</template>
        </el-table-column>
        <el-table-column label="结果" width="120">
          <template #default="{ row }">
            <span
              class="ht-num ht-abnormal"
              :class="row.abnormalStatus === 'high' ? 'ht-abnormal-high' : 'ht-abnormal-low'"
            >
              {{ row.resultText }}
            </span>
          </template>
        </el-table-column>
        <el-table-column label="单位" width="92">
          <template #default="{ row }">{{ row.unit || '—' }}</template>
        </el-table-column>
        <el-table-column label="参考范围" width="130">
          <template #default="{ row }">{{ row.referenceText || '—' }}</template>
        </el-table-column>
        <el-table-column label="判定" width="80" align="center">
          <template #default="{ row }">
            <AbnormalPill :status="row.abnormalStatus" />
          </template>
        </el-table-column>
        <el-table-column label="检查日期" width="160">
          <template #default="{ row }">{{ formatDate(row.testDate) }}</template>
        </el-table-column>
        <el-table-column label="报告来源" min-width="170" show-overflow-tooltip>
          <template #default="{ row }">
            <div class="src">{{ row.reportName }}</div>
            <div class="src-sub">{{ row.hospitalName || '医院未填写' }}</div>
          </template>
        </el-table-column>
        <el-table-column label="操作" width="90" fixed="right">
          <template #default="{ row }">
            <el-button text size="small" @click.stop="openDetail(row)">历史</el-button>
          </template>
        </el-table-column>
      </el-table>

      <div class="pager">
        <el-pagination
          background
          layout="total, prev, pager, next"
          :total="total"
          :current-page="query.page"
          :page-size="query.pageSize"
          @current-change="handlePage"
        />
      </div>
    </PanelCard>

    <el-drawer v-model="drawerVisible" size="560px" :title="detail?.row.itemName || '指标历史'">
      <div v-loading="detailLoading" class="drawer-body">
        <template v-if="detail">
          <div class="detail-head">
            <div>
              <div class="detail-value">
                <span
                  class="ht-num ht-abnormal"
                  :class="detail.row.abnormalStatus === 'high' ? 'ht-abnormal-high' : 'ht-abnormal-low'"
                >
                  {{ detail.row.resultText }}
                </span>
                <span class="unit">{{ detail.row.unit || '' }}</span>
                <AbnormalPill :status="detail.row.abnormalStatus" />
              </div>
              <div class="ht-muted" style="margin-top: 6px">
                {{ detail.row.memberName }} · {{ formatDate(detail.row.testDate) }} ·
                参考 {{ detail.row.referenceText || '未提供' }}
              </div>
            </div>
            <el-button size="small" @click="openReport(detail.row.reportId)">查看报告</el-button>
          </div>

          <div class="chart-block">
            <TrendChart :series="historySeries" :height="240" @open-report="openReport" />
          </div>

          <div class="history-list">
            <div class="history-title">历次记录</div>
            <div v-for="(point, index) in [...detail.history].reverse()" :key="index" class="history-row">
              <span class="date">{{ formatDate(point.date) }}</span>
              <span class="value ht-num">{{ point.resultText }} {{ point.unit || '' }}</span>
              <AbnormalPill :status="point.abnormalStatus" />
              <el-button text size="small" @click="openReport(point.reportId)">报告</el-button>
            </div>
          </div>
        </template>
      </div>
    </el-drawer>
  </div>
</template>

<style scoped>
.scope-note {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  color: var(--ht-text-2);
}

.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: center;
  padding: 2px 0;
}

.src {
  font-size: 12.5px;
}

.src-sub {
  font-size: 11px;
  color: var(--ht-text-2);
}

.pager {
  display: flex;
  justify-content: flex-end;
  padding-top: 14px;
}

.drawer-body {
  min-height: 200px;
}

.detail-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 8px;
}

.detail-value {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 22px;
  font-weight: 600;
}

.detail-value .unit {
  font-size: 13px;
  font-weight: 400;
  color: var(--ht-text-2);
}

.chart-block {
  border: 1px solid var(--ht-border);
  border-radius: 10px;
  padding: 8px;
  margin: 12px 0;
}

.history-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.history-title {
  font-size: 13px;
  font-weight: 600;
  margin-bottom: 6px;
}

.history-row {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 4px;
  border-bottom: 1px dashed var(--ht-border);
  font-size: 12.5px;
}

.history-row .date {
  color: var(--ht-text-2);
  min-width: 92px;
}

.history-row .value {
  flex: 1;
}
</style>
