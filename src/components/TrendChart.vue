<script setup lang="ts">
import { computed } from 'vue';
import VChart from 'vue-echarts';
import '@/utils/echarts';
import { chartAxisColors, chartTextStyle } from '@/utils/echarts';
import { isDarkTheme } from '@/utils/uiTheme';
import type { EChartsOption } from 'echarts';
import type { TrendSeries } from '@/types';

const props = withDefaults(
  defineProps<{
    series: TrendSeries | null;
    height?: number;
    showReference?: boolean;
  }>(),
  { height: 300, showReference: true },
);

const emit = defineEmits<{ (e: 'open-report', reportId: string): void }>();

const pointColor = (status: string): string => {
  const dark = isDarkTheme.value;
  switch (status) {
    case 'high':
      return dark ? '#F0A35C' : '#E8833A';
    case 'low':
      return dark ? '#5B95FF' : '#1D4ED8';
    case 'abnormal':
      return dark ? '#FF6B6F' : '#E5484D';
    case 'normal':
      return dark ? '#5B95FF' : '#3478F6';
    default:
      return dark ? '#9AA9BD' : '#8492A6';
  }
};

const option = computed(() => {
  const series = props.series;
  const points = series?.points ?? [];
  const dates = points.map((p) => p.date || '未记录日期');
  const refMin = points[0]?.referenceMin ?? null;
  const refMax = points[0]?.referenceMax ?? null;

  const markArea =
    props.showReference && refMin !== null && refMax !== null
      ? {
          silent: true,
          itemStyle: { color: 'rgba(43, 164, 113, 0.07)' },
          label: {
            show: true,
            position: 'insideTopLeft' as const,
            formatter: `参考范围 ${refMin} – ${refMax}`,
            color: chartAxisColors().label,
            fontSize: 11,
          },
          data: [[{ yAxis: refMin }, { yAxis: refMax }]],
        }
      : undefined;

  return {
    textStyle: chartTextStyle(),    grid: { left: 12, right: 20, top: 30, bottom: 8, containLabel: true },
    tooltip: {
      trigger: 'axis',
      borderWidth: 0,
      backgroundColor: isDarkTheme.value ? 'rgba(32,43,59,0.96)' : 'rgba(38,52,69,0.94)',
      textStyle: { color: isDarkTheme.value ? '#e7edf7' : '#ffffff', fontSize: 12 },
      formatter: (params: unknown) => {
        const list = Array.isArray(params) ? params : [params];
        const first = list[0] as { dataIndex?: number } | undefined;
        const idx = first?.dataIndex ?? 0;
        const point = points[idx];
        if (!point) return '';
        const ref =
          point.referenceMin !== null && point.referenceMax !== null
            ? `${point.referenceMin} – ${point.referenceMax}`
            : point.referenceMin !== null
              ? `≥ ${point.referenceMin}`
              : point.referenceMax !== null
                ? `≤ ${point.referenceMax}`
                : '未提供';
        return [
          `<div style="font-weight:600;margin-bottom:4px">${point.date || '日期未记录'}</div>`,
          `<div>结果：${point.resultText} ${point.unit ?? ''}</div>`,
          `<div>参考：${ref}</div>`,
          `<div>报告：${point.reportName}</div>`,
          `<div>医院：${point.hospitalName ?? '未填写'}</div>`,
          `<div style="opacity:.7;margin-top:4px">点击数据点可查看原始报告</div>`,
        ].join('');
      },
    },
    xAxis: {
      type: 'category',
      data: dates,
      boundaryGap: false,
      axisLine: { lineStyle: { color: chartAxisColors().axisLine } },
      axisTick: { show: false },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
    },
    yAxis: {
      type: 'value',
      name: series?.unit ?? '',
      nameTextStyle: { color: chartAxisColors().label, fontSize: 11, padding: [0, 0, 4, 0] },
      splitLine: { lineStyle: { color: chartAxisColors().splitLine } },
      axisLabel: { color: chartAxisColors().label, fontSize: 11 },
      scale: true,
    },
    series: [
      {
        type: 'line',
        smooth: 0.25,
        symbolSize: 8,
        lineStyle: { width: 2, color: '#3478F6' },
        itemStyle: { color: isDarkTheme.value ? '#5B95FF' : '#3478F6', borderWidth: 2, borderColor: chartAxisColors().surface },
        areaStyle: {
          color: {
            type: 'linear',
            x: 0,
            y: 0,
            x2: 0,
            y2: 1,
            colorStops: [
              { offset: 0, color: 'rgba(52,120,246,0.16)' },
              { offset: 1, color: 'rgba(52,120,246,0.01)' },
            ],
          },
        },
        data: points.map((p) => ({
          value: p.value,
          reportId: p.reportId,
          itemStyle: { color: pointColor(p.abnormalStatus) },
        })),
        markArea,
        markLine:
          props.showReference && (refMin !== null || refMax !== null)
            ? {
                silent: true,
                symbol: 'none',
                lineStyle: { type: 'dashed', color: chartAxisColors().markLine, width: 1 },
                label: { show: false },
                data: [
                  ...(refMin !== null ? [{ yAxis: refMin }] : []),
                  ...(refMax !== null ? [{ yAxis: refMax }] : []),
                ],
              }
            : undefined,
      },
    ],
  } as unknown as EChartsOption;
});

function handleClick(params: unknown): void {
  const data = (params as { data?: { reportId?: string } } | undefined)?.data;
  if (data?.reportId) emit('open-report', data.reportId);
}
</script>

<template>
  <div class="chart-wrap" :style="{ height: `${height}px` }">
    <VChart
      v-if="series && series.points.length > 0"
      :option="option"
      autoresize
      @click="handleClick"
    />
    <div v-else class="empty">
      暂无可绘制的数值型检测数据。定性结果不参与趋势图，避免误导。
    </div>
  </div>
</template>

<style scoped>
.chart-wrap {
  width: 100%;
}

.empty {
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ht-text-2);
  font-size: 13px;
  text-align: center;
  padding: 0 24px;
  line-height: 1.7;
}
</style>
