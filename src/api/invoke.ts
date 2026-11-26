import { invoke } from '@tauri-apps/api/core';
import type { ApiError } from '@/types';

/** 统一的后端错误：所有业务命令都以 { code, message } 结构返回。 */
export class ApiFailure extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = 'ApiFailure';
    this.code = code;
  }
}

function normalizeError(err: unknown): ApiFailure {
  if (err instanceof ApiFailure) return err;
  if (typeof err === 'string') {
    try {
      const parsed = JSON.parse(err) as ApiError;
      if (parsed && typeof parsed.code === 'string') {
        return new ApiFailure(parsed.code, parsed.message ?? '操作失败。');
      }
    } catch {
      /* 非 JSON 错误串，继续走兜底 */
    }
    return new ApiFailure('UNKNOWN', err);
  }
  if (err && typeof err === 'object') {
    const candidate = err as Partial<ApiError>;
    if (typeof candidate.code === 'string') {
      return new ApiFailure(candidate.code, candidate.message ?? '操作失败。');
    }
  }
  return new ApiFailure('UNKNOWN', '操作失败，请重试。');
}

/** 唯一的前后端通信入口：统一 invoke 封装，禁止在组件内直接书写 SQL 或访问数据库。 */
export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw normalizeError(err);
  }
}

/** 会话级错误码：需要回到解锁页。 */
export const SESSION_ERROR_CODES = ['DB_LOCKED', 'SESSION_EXPIRED'];

export function isSessionError(err: unknown): boolean {
  return err instanceof ApiFailure && SESSION_ERROR_CODES.includes(err.code);
}

export function errorMessage(err: unknown): string {
  if (err instanceof ApiFailure) return err.message;
  if (err instanceof Error) return err.message;
  return '操作失败，请重试。';
}
