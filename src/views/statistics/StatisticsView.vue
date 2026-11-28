<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import VChart from 'vue-echarts';
import '@/utils/echarts';
import { chartAxisColors, chartColors, chartTextStyle } from '@/utils/echarts';
import PanelCard from '@/components/PanelCard.vue';
import TrendChart from '@/components/TrendChart.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import {
  getIndicatorOptions,
  getIndicatorTrend,
  getStatsOverview,
} from '@/api/statistics';
import { useSessionStore } from '@/stores/session';
import { dataVersion } from '@/utils/dataRefresh';
import { notifyError } from '@/utils/feedback';
import type { IndicatorOption, StatsOverview, TrendSeries } from '@/types';
import type { EChartsOption } from 'echarts';

const router = useRouter();
const session = useSessionStore();

const overview = ref<StatsOverview | null>(null);
const indicators = ref<IndicatorOption[]>([]);
const series = ref<TrendSeries | null>(null);
const selectedItem = ref('');
const selectedUnit = ref('');
const dateRange = ref<string[]>([]);
const loading = ref(false);
const trendLoading = ref(false);

const memberId = computed(() => session.currentMemberId);
const availableUnits = computed(() => series.value?.availableUnits ?? []);

const yearlyOption = computed<EChartsOption>(() => ({
  textStyle: chartTextStyle(),
  grid: { left: 8, right: 12, top: 18, bottom: 4, containLabel: true },
  tooltip: { trigger: 'axis', borderWidth: 0 },
  xAxis: {
    type: 'category',
    data: (overview.value?.yearly ?? []).map((i) => i.name),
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
      barMaxWidth: 32,
      itemStyle: { color: '#3478F6', borderRadius: [4, 4, 0, 0] },
      data: (overview.value?.yearly ?? []).map((i) => i.value),
    },
  ],
}));

const hospitalOption = computed<EChartsOption>(() => {
  const items = (overview.value?.byHospital ?? []).slice(0, 6).reverse();
  return {
    textStyle: chartTextStyle(),
    grid: { left: 8, right: 20, top: 10, bottom: 4, containLabel: true },
    tooltip: { trigger: 'axis', borderWidth: 0, axisPointer: { type: 'shadow' } },
    xAxis: {
      type: 'value',
      minInterval: 1,
      splitLine: { lineStyle: { color: chartAxisColors().splitLine } },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
    },
    yAxis: {
      type: 'category',
      data: items.map((i) => i.name),
      axisTick: { show: false },
      axisLine: { lineStyle: { color: chartAxisColors().axisLine } },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 14,
        itemStyle: { color: '#7C6CF0', borderRadius: [0, 4, 4, 0] },
        data: items.map((i) => i.value),
      },
    ],
  };
});

const abnormalOption = computed<EChartsOption>(() => {
  const items = (overview.value?.abnormalRanking ?? []).slice(0, 8).reverse();
  return {
    textStyle: chartTextStyle(),
    grid: { left: 8, right: 24, top: 10, bottom: 4, containLabel: true },
    tooltip: { trigger: 'axis', borderWidth: 0, axisPointer: { type: 'shadow' } },
    xAxis: {
      type: 'value',
      minInterval: 1,
      splitLine: { lineStyle: { color: chartAxisColors().splitLine } },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
    },
    yAxis: {
      type: 'category',
      data: items.map((i) => i.name),
      axisTick: { show: false },
      axisLine: { lineStyle: { color: chartAxisColors().axisLine } },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 14,
        itemStyle: { color: '#E8833A', borderRadius: [0, 4, 4, 0] },
        data: items.map((i) => i.value),
      },
    ],
  };
});

const typeOption = computed<EChartsOption>(() => {
  const items = overview.value?.byType ?? [];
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
      textStyle: { fontSize: 11, color: chartAxisColors().label },
    },
    series: [
      {
        type: 'pie',
        radius: ['50%', '72%'],
        center: ['34%', '50%'],
        label: { show: false },
        itemStyle: { borderWidth: 2, borderColor: chartAxisColors().surface },
        data: items.map((i) => ({ name: i.name, value: i.value })),
      },
    ],
  };
});

const categoryOption = computed<EChartsOption>(() => {
  const items = overview.value?.byCategory ?? [];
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
      textStyle: { fontSize: 11, color: chartAxisColors().label },
    },
    series: [
      {
        type: 'pie',
        radius: ['50%', '72%'],
        center: ['34%', '50%'],
        label: { show: false },
        itemStyle: { borderWidth: 2, borderColor: chartAxisColors().surface },
        data: items.map((i) => ({ name: i.name, value: i.value })),
      },
    ],
  };
});

async function loadIndicators(): Promise<void> {
  if (!memberId.value) {
    indicators.value = [];
    series.value = null;
    selectedItem.value = '';
    return;
  }
  try {
    indicators.value = await getIndicatorOptions(memberId.value);
    if (indicators.value.length === 0) {
      series.value = null;
      selectedItem.value = '';
      return;
    }
    if (!indicators.value.some((i) => i.itemId === selectedItem.value)) {
      selectedItem.value = indicators.value[0].itemId;
    }
    await loadTrend(true);
  } catch (err) {
    notifyError(err);
  }
}

async function loadTrend(resetUnit = false): Promise<void> {
  if (!memberId.value || !selectedItem.value) return;
  trendLoading.value = true;
  try {
    const result = await getIndicatorTrend({
      memberId: memberId.value,
      itemKey: selectedItem.value,
      startDate: dateRange.value?.[0] || null,
      endDate: dateRange.value?.[1] || null,
      unit: resetUnit ? null : selectedUnit.value || null,
    });
    series.value = result;
    selectedUnit.value = result.unit;
  } catch (err) {
    notifyError(err);
  } finally {
    trendLoading.value = false;
  }
}

async function loadOverview(): Promise<void> {
  loading.value = true;
  try {
    overview.value = await getStatsOverview(memberId.value || null);
  } catch (err) {
    notifyError(err);
  } finally {
    loading.value = false;
  }
}

function openReport(reportId: string): void {
  router.push({ name: 'report-detail', params: { id: reportId } });
}

onMounted(async () => {
  await Promise.all([loadOverview(), loadIndicators()]);
});

watch(memberId, async () => {
  await Promise.all([loadOverview(), loadIndicators()]);
});

watch(dataVersion, () => {
  if (!session.unlocked) return;
  void Promise.all([loadOverview(), loadIndicators()]);
});

watch(selectedItem, async () => {
  selectedUnit.value = '';
  await loadTrend(true);
});

watch(selectedUnit, async (value, old) => {
  if (value && value !== old) await loadTrend(false);
});
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">统计分析</h1>
        <p class="ht-page-desc">
          指标趋势按成员独立计算；不同单位、不同检测方法的数据不会强行换算混合。
        </p>
      </div>
      <div class="scope-note">
        <SvgIcon name="users" :size="14" color="#8492A6" />
        当前范围：{{ session.scopeLabel }}
      </div>
    </div>

    <el-alert
      v-if="!memberId"
      type="info"
      :closable="false"
      show-icon
      title="请先在顶部选择一位家庭成员"
      description="全家庭视图只汇总报告数量，不做个人指标趋势的混合计算。"
      style="margin-bottom: 16px"
    />

    <PanelCard title="指标趋势" subtitle="选择检测项目查看历次结果变化">
      <template #extra>
        <span class="ht-muted">{{ overview?.totalReports ?? 0 }} 份报告 · {{ overview?.totalItems ?? 0 }} 条结果</span>
      </template>

      <div class="filters">
        <el-select
          v-model="selectedItem"
          filterable
          placeholder="选择检测项目"
          style="width: 260px"
          :disabled="!memberId || indicators.length === 0"
        >
          <el-option
            v-for="item in indicators"
            :key="item.itemId"
            :value="item.itemId"
            :label="`${item.itemName}${item.abbreviation ? ` (${item.abbreviation})` : ''} · ${item.pointCount} 次`"
          />
        </el-select>
        <el-select
          v-model="selectedUnit"
          placeholder="单位"
          style="width: 140px"
          :disabled="availableUnits.length === 0"
        >
          <el-option v-for="u in availableUnits" :key="u" :value="u" :label="u" />
        </el-select>
        <el-date-picker
          v-model="dateRange"
          type="daterange"
          value-format="YYYY-MM-DD"
          start-placeholder="开始日期"
          end-placeholder="结束日期"
          style="width: 250px"
        />
        <el-button :loading="trendLoading" @click="loadTrend(false)">应用</el-button>
      </div>

      <div v-if="series" class="trend-head">
        <div class="trend-title">
          {{ series.itemName }}
          <span class="unit">单位：{{ series.unit }}</span>
          <span class="count">{{ series.points.length }} 个数据点</span>
        </div>
        <div v-if="series.mixedUnitNote" class="mixed">{{ series.mixedUnitNote }}</div>
      </div>

      <TrendChart :series="series" :height="320" @open-report="openReport" />
    </PanelCard>

    <div class="grid-2">
      <PanelCard title="年度检测报告数">
        <div class="chart">
          <VChart v-if="(overview?.yearly?.length ?? 0) > 0" :option="yearlyOption" autoresize />
          <div v-else class="ht-empty">暂无数据。</div>
        </div>
      </PanelCard>
      <PanelCard title="报告类型分布">
        <div class="chart">
          <VChart v-if="(overview?.byType?.length ?? 0) > 0" :option="typeOption" autoresize />
          <div v-else class="ht-empty">暂无数据。</div>
        </div>
      </PanelCard>
      <PanelCard title="所属子分类分布" subtitle="按报告级分类统计">
        <div class="chart">
          <VChart v-if="(overview?.byCategory?.length ?? 0) > 0" :option="categoryOption" autoresize />
          <div v-else class="ht-empty">暂无数据。</div>
        </div>
      </PanelCard>
      <PanelCard title="检测医院分布">
        <div class="chart">
          <VChart v-if="(overview?.byHospital?.length ?? 0) > 0" :option="hospitalOption" autoresize />
          <div v-else class="ht-empty">暂无数据。</div>
        </div>
      </PanelCard>
    </div>

    <div class="grid-2">
      <PanelCard title="异常项目排行" subtitle="按超出参考范围次数统计">
        <div class="chart">
          <VChart v-if="(overview?.abnormalRanking?.length ?? 0) > 0" :option="abnormalOption" autoresize />
          <div v-else class="ht-empty">暂无异常记录。</div>
        </div>
      </PanelCard>
    </div>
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
  margin-bottom: 12px;
}

.trend-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 6px;
}

.trend-title {
  font-size: 13.5px;
  font-weight: 600;
  display: flex;
  align-items: baseline;
  gap: 10px;
}

.trend-title .unit,
.trend-title .count {
  font-size: 11.5px;
  font-weight: 400;
  color: var(--ht-text-2);
}

.mixed {
  font-size: 11.5px;
  color: #9a5a1f;
  background: var(--ht-high-weak);
  padding: 5px 10px;
  border-radius: 7px;
  max-width: 62%;
  line-height: 1.5;
}

.grid-2 {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  margin-top: 16px;
}

.chart {
  height: 220px;
}

</style>
