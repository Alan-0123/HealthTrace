import { call } from './invoke';
import type {
  AbnormalityDetail,
  AbnormalRow,
  ArchiveView,
  DashboardSummary,
  HealthReminder,
  IndicatorOption,
  PageResult,
  ReminderInput,
  StatsOverview,
  TrendSeries,
} from '@/types';

export function getDashboardSummary(memberId?: string | null): Promise<DashboardSummary> {
  return call<DashboardSummary>('get_dashboard_summary', { memberId: memberId ?? null });
}

export function getIndicatorOptions(memberId: string): Promise<IndicatorOption[]> {
  return call<IndicatorOption[]>('get_indicator_options', { memberId });
}

export function getIndicatorTrend(params: {
  memberId: string;
  itemKey: string;
  startDate?: string | null;
  endDate?: string | null;
  unit?: string | null;
}): Promise<TrendSeries> {
  return call<TrendSeries>('get_indicator_trend', {
    memberId: params.memberId,
    itemKey: params.itemKey,
    startDate: params.startDate ?? null,
    endDate: params.endDate ?? null,
    unit: params.unit ?? null,
  });
}

export function getStatsOverview(memberId?: string | null): Promise<StatsOverview> {
  return call<StatsOverview>('get_stats_overview', { memberId: memberId ?? null });
}

export function getHealthArchive(memberId: string): Promise<ArchiveView> {
  return call<ArchiveView>('get_health_archive', { memberId });
}

export function getReminders(memberId?: string | null): Promise<HealthReminder[]> {
  return call<HealthReminder[]>('get_reminders', { memberId: memberId ?? null });
}

export function createReminder(data: ReminderInput): Promise<string> {
  return call<string>('create_reminder', { data });
}

export function deleteReminder(reminderId: string): Promise<void> {
  return call<void>('delete_reminder', { reminderId });
}

export function getAbnormalList(params: {
  memberId?: string | null;
  itemKey?: string | null;
  dateFrom?: string | null;
  dateTo?: string | null;
  page?: number;
  pageSize?: number;
}): Promise<PageResult<AbnormalRow>> {
  return call<PageResult<AbnormalRow>>('get_abnormal_list', {
    memberId: params.memberId ?? null,
    itemKey: params.itemKey ?? null,
    dateFrom: params.dateFrom ?? null,
    dateTo: params.dateTo ?? null,
    page: params.page ?? 1,
    pageSize: params.pageSize ?? 20,
  });
}

export function getAbnormalDetail(rowId: string): Promise<AbnormalityDetail> {
  return call<AbnormalityDetail>('get_abnormal_detail', { rowId });
}
