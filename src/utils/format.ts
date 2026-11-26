import type { AbnormalStatus } from '@/types';

export function formatDateTime(ms: number | null | undefined): string {
  if (!ms) return '—';
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(
    d.getMinutes(),
  )}`;
}

export function formatDate(value: string | null | undefined): string {
  return value && value.trim() ? value : '—';
}

export function formatFileSize(bytes: number | null | undefined): string {
  if (!bytes || bytes <= 0) return '—';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function abnormalLabel(status: AbnormalStatus | string): string {
  switch (status) {
    case 'high':
      return '偏高';
    case 'low':
      return '偏低';
    case 'abnormal':
      return '异常';
    case 'normal':
      return '正常';
    default:
      return '未判定';
  }
}

export function abnormalClass(status: AbnormalStatus | string): string {
  switch (status) {
    case 'high':
      return 'ht-pill ht-pill-high';
    case 'low':
      return 'ht-pill ht-pill-low';
    case 'abnormal':
      return 'ht-pill ht-pill-danger';
    case 'normal':
      return 'ht-pill ht-pill-normal';
    default:
      return 'ht-pill';
  }
}

export function importStatusLabel(status: string): string {
  switch (status) {
    case 'pending':
      return '待处理';
    case 'running':
      return '识别中';
    case 'needs_review':
      return '待复核';
    case 'completed':
      return '已完成';
    case 'failed':
      return '失败';
    case 'discarded':
      return '已丢弃';
    case 'succeeded':
      return '成功';
    default:
      return status;
  }
}

export function genderLabel(gender: string): string {
  if (gender === 'male') return '男';
  if (gender === 'female') return '女';
  return '未填写';
}

export function calcAge(birthday: string | null): number | null {
  if (!birthday) return null;
  const birth = new Date(`${birthday}T00:00:00`);
  if (Number.isNaN(birth.getTime())) return null;
  const now = new Date();
  let age = now.getFullYear() - birth.getFullYear();
  const beforeBirthday =
    now.getMonth() < birth.getMonth() ||
    (now.getMonth() === birth.getMonth() && now.getDate() < birth.getDate());
  if (beforeBirthday) age -= 1;
  return age >= 0 && age < 150 ? age : null;
}

export function bmi(height: number | null, weight: number | null): string {
  if (!height || !weight) return '—';
  const meters = height / 100;
  const value = weight / (meters * meters);
  if (!Number.isFinite(value)) return '—';
  return value.toFixed(1);
}

export function statusTagType(status: string): 'success' | 'warning' | 'danger' | 'info' | 'primary' {
  switch (status) {
    case 'completed':
    case 'succeeded':
    case 'success':
      return 'success';
    case 'needs_review':
    case 'running':
      return 'warning';
    case 'failed':
      return 'danger';
    case 'restored':
      return 'primary';
    default:
      return 'info';
  }
}
