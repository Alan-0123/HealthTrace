import { ref } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';

/** 界面主题：浅色 / 深色 / 跟随系统。 */
export type UiTheme = 'light' | 'dark' | 'system';

/** 当前是否为深色显示；图表等 JS 绘制内容据此即时重绘。 */
export const isDarkTheme = ref(false);

const THEME_KEY = 'healthtrace.ui.theme';
const DARK_CLASS = 'dark';
let mediaQuery: MediaQueryList | null = null;
let currentMode: UiTheme = 'light';

export function normalizeUiTheme(value: unknown): UiTheme {
  return value === 'dark' || value === 'system' ? value : 'light';
}

function systemDark(): boolean {
  return typeof window.matchMedia === 'function'
    ? window.matchMedia('(prefers-color-scheme: dark)').matches
    : false;
}

/** 同步原生窗口标题栏主题；非 Tauri 环境或权限不足时静默忽略。 */
function syncWindowTheme(): void {
  try {
    const theme = currentMode === 'system' ? null : currentMode;
    void getCurrentWindow()
      .setTheme(theme)
      .catch(() => {
        /* 权限未授予或非 Windows 平台时忽略 */
      });
  } catch {
    /* 浏览器预览等非 Tauri 环境不支持原生标题栏 */
  }
}

function syncDarkClass(): void {
  const dark = currentMode === 'dark' || (currentMode === 'system' && systemDark());
  isDarkTheme.value = dark;
  document.documentElement.classList.toggle(DARK_CLASS, dark);
  document.documentElement.dataset.uiTheme = currentMode;
  document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
  syncWindowTheme();
}

function watchSystemTheme(): void {
  if (typeof window.matchMedia !== 'function') return;
  if (!mediaQuery) {
    mediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
    mediaQuery.addEventListener('change', () => {
      if (currentMode === 'system') syncDarkClass();
    });
  }
}

/** 应用主题；persist=true 时同时写入本地显示偏好，供解锁前使用。 */
export function applyUiTheme(value: unknown, persist = false): void {
  currentMode = normalizeUiTheme(value);
  if (persist) {
    try {
      localStorage.setItem(THEME_KEY, currentMode);
    } catch {
      /* 存储不可用时仅本次会话生效 */
    }
  }
  watchSystemTheme();
  syncDarkClass();
}

/** 解锁前先套用本地显示偏好，避免闪白；默认浅色。 */
export function loadStoredUiTheme(): void {
  let stored: string | null = null;
  try {
    stored = localStorage.getItem(THEME_KEY);
  } catch {
    /* 忽略存储异常 */
  }
  applyUiTheme(stored ?? 'light');
}
