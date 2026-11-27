import { ref, watch } from 'vue';
import { call } from '@/api/invoke';
import type { ReportType } from '@/types';

/**
 * 「检查类型」的跨页共享状态。
 *
 * 导入页与复核页共用 `system_config.default_report_type` 作为唯一数据源：
 * 任一侧修改后写回后端，另一侧在挂载或窗口重新聚焦时读取最新值，
 * 从而保证两处显示的检查类型始终一致。
 *
 * 之所以不放在 Pinia：该值需要持久化到数据库（重启后仍生效），
 * 且页面间跳转会重新挂载，直接以数据库为权威来源最简单可靠。
 */
const current = ref<ReportType>('检验报告');
const syncing = ref(false);

/** 从后端读取当前检查类型。 */
export async function loadReportType(): Promise<ReportType> {
  try {
    const value = await call<string>('get_report_type_preference');
    current.value = value as ReportType;
  } catch {
    // 读取失败保持当前值，不打断用户操作。
  }
  return current.value;
}

/** 写入检查类型并同步本地状态，返回后端归一化后的值。 */
export async function saveReportType(value: ReportType): Promise<ReportType> {
  syncing.value = true;
  try {
    const normalized = await call<string>('set_report_type_preference', {
      reportType: value,
    });
    current.value = normalized as ReportType;
    return current.value;
  } finally {
    syncing.value = false;
  }
}

/**
 * 在页面中绑定检查类型：
 * - 挂载时读取后端值；
 * - 本地改动时写回后端；
 * - 窗口重新聚焦时重新读取，捕捉另一页面的修改。
 */
export function useReportTypeSync(onExternalChange?: (value: ReportType) => void) {
  const local = ref<ReportType>('检验报告');

  async function pull(): Promise<void> {
    const value = await loadReportType();
    if (value !== local.value) {
      local.value = value;
      onExternalChange?.(value);
    }
  }

  watch(local, async (value) => {
    if (value === current.value) return;
    await saveReportType(value);
  });

  return { local, pull, syncing };
}

/** 供非 setup 上下文（如事件回调）读取当前共享值。 */
export function currentReportType(): ReportType {
  return current.value;
}
