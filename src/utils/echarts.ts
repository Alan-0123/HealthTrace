import { use } from 'echarts/core';
import { BarChart, LineChart, PieChart } from 'echarts/charts';
import {
  GridComponent,
  LegendComponent,
  MarkAreaComponent,
  MarkLineComponent,
  TitleComponent,
  TooltipComponent,
} from 'echarts/components';
import { CanvasRenderer } from 'echarts/renderers';

/** 统一按需注册 ECharts 组件，避免打包全量 echarts。 */
use([
  CanvasRenderer,
  LineChart,
  BarChart,
  PieChart,
  GridComponent,
  TooltipComponent,
  LegendComponent,
  MarkAreaComponent,
  MarkLineComponent,
  TitleComponent,
]);

import { isDarkTheme } from './uiTheme';

const LIGHT_COLORS = ['#3478F6', '#2BA471', '#E8833A', '#8492A6', '#7C6CF0', '#3FA9C9'];
const DARK_COLORS = ['#5B95FF', '#3ECF8E', '#F0A35C', '#9AA9BD', '#9A8CFF', '#5BC6DD'];

/** 图表配色随主题返回，组件 computed 会随 isDarkTheme 自动重算。 */
export function chartColors(): string[] {
  return isDarkTheme.value ? DARK_COLORS : LIGHT_COLORS;
}

export function chartTextStyle(): { color: string; fontFamily: string } {
  return {
    color: isDarkTheme.value ? '#AAB8CC' : '#5b6b82',
    fontFamily: "'Microsoft YaHei UI', 'Microsoft YaHei', sans-serif",
  };
}

export function chartAxisColors(): {
  axisLine: string;
  splitLine: string;
  label: string;
  surface: string;
  markLine: string;
} {
  return isDarkTheme.value
    ? {
        axisLine: '#2b384c',
        splitLine: '#243044',
        label: '#9aa9bd',
        surface: '#1a2331',
        markLine: '#4a5d78',
      }
    : {
        axisLine: '#e6edf7',
        splitLine: '#f0f4fa',
        label: '#8492a6',
        surface: '#ffffff',
        markLine: '#b9c6d8',
      };
}
