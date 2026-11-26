import { ElMessage } from 'element-plus';
import { errorMessage, isSessionError } from '@/api/invoke';

let sessionExpiredHandler: (() => void) | null = null;

/** 由 App.vue 注册：会话失效时统一回到解锁页。 */
export function registerSessionExpiredHandler(handler: () => void): void {
  sessionExpiredHandler = handler;
}

export function notifyError(err: unknown): void {
  if (isSessionError(err)) {
    ElMessage.warning('会话已锁定，请重新输入主密码。');
    sessionExpiredHandler?.();
    return;
  }
  ElMessage.error(errorMessage(err));
}

export function notifySuccess(message: string): void {
  ElMessage.success(message);
}
