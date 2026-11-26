import { getSettings } from '@/api/auth';
import { applyUiTheme, loadStoredUiTheme } from './uiTheme';

/**
 * 界面字号（整体显示缩放）。
 *
 * 只缩放应用主体 #app：
 * - 界面内所有文字、控件按同一比例放大，不会“字体变大但控件不变”；
 * - Element Plus 的下拉、弹窗等浮层 teleport 到 body，不参与 #app 缩放，
 *   定位坐标与视口一致，避免非 100% 时下拉框错位；
 * - 不对宽高做倒数补偿：zoom 元素内的百分比宽高本身按缩放后的包含块计算，
 *   再乘倒数会造成二次缩小，导致内容区只剩约 3/4 宽度、右侧大面积留白。
 *
 * 仅修改显示层样式，不写入浏览器存储；配置值来自加密数据库内的非敏感 system_config。
 */
export function applyUiFontScale(percent: number | null | undefined): void {
  const value = Number(percent);
  const scale = Number.isFinite(value) && value >= 90 && value <= 130 ? value / 100 : 1;

  const root = document.documentElement;
  root.style.setProperty('--ht-font-scale', String(scale));
  root.classList.toggle('ht-zoom-high', scale > 1.05);

  const app = document.getElementById('app');
  if (app) app.style.zoom = String(scale);

  // zoom 会改变内容区的布局宽度但不触发 window.resize，通知布局层重算断点。
  window.dispatchEvent(new Event('ht-ui-scale-change'));
}

/** 解锁后读取并应用用户保存的界面设置；读取失败时保持默认字号。 */
export async function loadUiPreferences(): Promise<void> {
  try {
    const settings = await getSettings();
    applyUiFontScale(settings.uiFontScale);
    applyUiTheme(settings.uiTheme, true);
  } catch {
    applyUiFontScale(100);
    loadStoredUiTheme();
  }
}
