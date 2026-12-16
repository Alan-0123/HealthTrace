import { call } from './invoke';
import type {
  BackupRecord,
  BackupStatus,
  BackupVerifyResult,
  DeleteBackupOutcome,
  RestoreOutcome,
} from '@/types';

export function getBackupStatus(): Promise<BackupStatus> {
  return call<BackupStatus>('get_backup_status');
}

export function getBackupRecords(): Promise<BackupRecord[]> {
  return call<BackupRecord[]>('get_backup_records');
}

export function createBackup(
  targetDir?: string | null,
  includeFiles = true,
): Promise<BackupRecord> {
  return call<BackupRecord>('create_backup', {
    targetDir: targetDir ?? null,
    includeFiles,
  });
}

export function deleteBackup(recordId: string): Promise<DeleteBackupOutcome> {
  return call<DeleteBackupOutcome>('delete_backup', { recordId });
}

export function verifyBackup(backupPath: string): Promise<BackupVerifyResult> {
  return call<BackupVerifyResult>('verify_backup', { backupPath });
}

export function restoreBackup(backupPath: string): Promise<RestoreOutcome> {
  return call<RestoreOutcome>('restore_backup', { backupPath });
}
