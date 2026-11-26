import { call } from './invoke';
import type {
  AppSettings,
  AppStatus,
  PasswordChangeOutcome,
  SettingsPatch,
} from '@/types';

export function getAppStatus(): Promise<AppStatus> {
  return call<AppStatus>('get_app_status');
}

export function initDatabase(password: string): Promise<AppStatus> {
  return call<AppStatus>('init_database', { password });
}

export function unlockDatabase(password: string): Promise<AppStatus> {
  return call<AppStatus>('unlock_database', { password });
}

export function lockDatabase(): Promise<void> {
  return call<void>('lock_database');
}

export function setAutoLock(minutes: number): Promise<number> {
  return call<number>('set_auto_lock', { minutes });
}

/** 修改主密码：数据库与全部加密报告会同步换密钥，当前会话保持解锁。 */
export function changePassword(
  currentPassword: string,
  newPassword: string,
): Promise<PasswordChangeOutcome> {
  return call<PasswordChangeOutcome>('change_password', {
    data: { currentPassword, newPassword },
  });
}

export function getSettings(): Promise<AppSettings> {
  return call<AppSettings>('get_settings');
}

export function updateSettings(patch: SettingsPatch): Promise<AppSettings> {
  return call<AppSettings>('update_settings', { patch });
}

/** 导出明文 SQLite 副本（需再次输入当前主密码确认，返回数据库对象数量）。 */
export function exportPlainCopy(password: string, outPath: string): Promise<number> {
  return call<number>('export_plain_copy', { password, outPath });
}
