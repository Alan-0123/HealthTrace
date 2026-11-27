<script setup lang="ts">
import { nextTick, ref, watch } from 'vue';
import { useRoute, useRouter, type RouteLocationNormalizedLoaded } from 'vue-router';
import SvgIcon from '@/components/SvgIcon.vue';
import { pendingClosePath } from '@/composables/useNavTabs';

interface NavTab {
  path: string;
  title: string;
  closable: boolean;
}

const STORAGE_KEY = 'healthtrace.nav.tabs';
const MAX_TABS = 12;

const HOME: NavTab = { path: '/dashboard', title: '首页', closable: false };

const route = useRoute();
const router = useRouter();

const tabs = ref<NavTab[]>([]);
const strip = ref<HTMLElement | null>(null);

function routeTab(current: RouteLocationNormalizedLoaded): NavTab | null {
  if (!current.name || current.meta.public) return null;
  return {
    path: current.path,
    title: String(current.meta.title ?? '未命名页面'),
    closable: current.name !== 'dashboard',
  };
}

/** 恢复本次会话的标签：始终保证“首页”在首位。 */
function restore(): void {
  let stored: NavTab[] = [];
  try {
    const raw = sessionStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed: unknown = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        stored = parsed
          .filter((t): t is NavTab => Boolean(t) && typeof (t as NavTab).path === 'string')
          .map((t) => ({
            path: t.path,
            title: String(t.title ?? '未命名页面'),
            closable: t.path !== HOME.path,
          }));
      }
    }
  } catch {
    stored = [];
  }
  const list = [HOME, ...stored.filter((t) => t.path !== HOME.path)];
  const seen = new Set<string>();
  tabs.value = list.filter((t) => {
    if (seen.has(t.path)) return false;
    seen.add(t.path);
    return true;
  });
}

function persist(): void {
  try {
    sessionStorage.setItem(STORAGE_KEY, JSON.stringify(tabs.value));
  } catch {
    /* 存储不可用时仅本会话内存态生效 */
  }
}

function isActive(tab: NavTab): boolean {
  return tab.path === route.path;
}

/** 当前路由入栈：同名不同路径（详情页/复核页）替换旧标签，避免出现多个同名标签。 */
function syncTab(): void {
  const tab = routeTab(route);
  if (!tab) return;

  const existing = tabs.value.find((t) => t.path === tab.path);
  if (existing) {
    existing.title = tab.title;
    persist();
    return;
  }

  const sameTitle = tabs.value.find((t) => t.closable && t.title === tab.title);
  if (sameTitle) {
    tabs.value.splice(tabs.value.indexOf(sameTitle), 1);
  }

  tabs.value.push(tab);
  if (tabs.value.length > MAX_TABS) {
    const index = tabs.value.findIndex((t) => t.closable && t.path !== tab.path);
    if (index >= 0) tabs.value.splice(index, 1);
  }
  persist();
}

async function scrollActiveIntoView(): Promise<void> {
  await nextTick();
  const el = strip.value;
  const active = el?.querySelector<HTMLElement>('.nav-tab.active');
  if (!el || !active) return;
  if (el.scrollWidth <= el.clientWidth) return;
  // 用相对可视区的位置计算，避免 offsetLeft 的 offsetParent 基准差异。
  const stripBox = el.getBoundingClientRect();
  const activeBox = active.getBoundingClientRect();
  const delta = activeBox.left - stripBox.left;
  const target = el.scrollLeft + delta - (stripBox.width - activeBox.width) / 2;
  const maxLeft = el.scrollWidth - el.clientWidth;
  el.scrollLeft = Math.min(Math.max(0, target), maxLeft);
}

function activate(tab: NavTab): void {
  if (!isActive(tab)) void router.push(tab.path);
}

function close(tab: NavTab, event: MouseEvent): void {
  event.stopPropagation();
  if (!tab.closable) return;
  const index = tabs.value.indexOf(tab);
  if (index < 0) return;
  const wasActive = isActive(tab);
  tabs.value.splice(index, 1);
  persist();
  if (wasActive) {
    const next = tabs.value[index] ?? tabs.value[index - 1] ?? HOME;
    void router.push(next.path);
  }
}

function closeOthers(): void {
  const currentPath = route.path;
  tabs.value = tabs.value.filter((t) => !t.closable || t.path === currentPath);
  persist();
}

/** 竖向滚轮转横向滚动：标签过多时无需按住 Shift。 */
function onWheel(event: WheelEvent): void {
  const el = strip.value;
  if (!el || el.scrollWidth <= el.clientWidth) return;
  if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
  el.scrollLeft += event.deltaY;
  event.preventDefault();
}

restore();
watch(
  () => route.fullPath,
  () => {
    syncTab();
    void scrollActiveIntoView();
  },
  { immediate: true },
);

/**
 * 消费页面发来的「关闭指定标签」请求。
 *
 * 复核页在确认保存或丢弃后调用 `requestCloseTab`，此处移除对应标签，
 * 避免标签栏残留指向已终结候选的「识别复核」标签。
 */
watch(pendingClosePath, (path) => {
  if (!path) return;
  const index = tabs.value.findIndex((t) => t.path === path && t.closable);
  if (index >= 0) {
    tabs.value.splice(index, 1);
    persist();
  }
  pendingClosePath.value = null;
});
</script>

<template>
  <nav class="nav-tabs" aria-label="已打开页面">
    <div ref="strip" class="tab-strip" @wheel="onWheel">
      <button
        v-for="tab in tabs"
        :key="tab.path"
        type="button"
        class="nav-tab"
        :class="{ active: isActive(tab) }"
        :title="tab.title"
        @click="activate(tab)"
      >
        <span class="tab-title">{{ tab.title }}</span>
        <span
          v-if="tab.closable"
          class="tab-close"
          role="button"
          :aria-label="`关闭 ${tab.title}`"
          @click="close(tab, $event)"
        >
          <SvgIcon name="close" :size="11" />
        </span>
      </button>
    </div>

    <div class="tab-actions">
      <el-tooltip content="仅保留当前标签与首页" placement="bottom">
        <button type="button" class="tab-action" @click="closeOthers">
          <SvgIcon name="close" :size="12" />
          <span class="action-text">关闭其他</span>
        </button>
      </el-tooltip>
    </div>
  </nav>
</template>

<style scoped>
.nav-tabs {
  flex: none;
  height: 40px;
  display: flex;
  align-items: stretch;
  gap: 8px;
  padding: 0 20px;
  background: var(--ht-card);
  border-bottom: 1px solid var(--ht-border);
  min-width: 0;
}

.tab-strip {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: stretch;
  gap: 4px;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}

.tab-strip::-webkit-scrollbar {
  display: none;
}

.nav-tab {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 190px;
  padding: 0 12px;
  margin: 6px 0;
  border: 1px solid transparent;
  border-radius: 8px;
  background: transparent;
  color: var(--ht-text-3);
  font-size: 13px;
  line-height: 1;
  cursor: pointer;
  transition: background 0.16s ease, color 0.16s ease, border-color 0.16s ease;
  position: relative;
}

.nav-tab:hover {
  background: var(--ht-surface-hover);
  color: var(--ht-primary);
}

.nav-tab.active {
  background: var(--ht-primary-weak);
  border-color: transparent;
  color: var(--ht-primary);
  font-weight: 600;
}

.tab-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 15px;
  height: 15px;
  border-radius: 4px;
  color: var(--ht-text-4);
  opacity: 0;
  visibility: hidden;
  transition: opacity 0.14s ease, visibility 0.14s ease, background 0.14s ease,
    color 0.14s ease;
}

.nav-tab:hover .tab-close,
.nav-tab.active .tab-close {
  opacity: 1;
  visibility: visible;
}

.tab-close:hover {
  background: rgba(37, 99, 235, 0.12);
  color: var(--ht-primary);
}

.tab-actions {
  flex: none;
  display: flex;
  align-items: center;
}

.tab-action {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 26px;
  padding: 0 8px;
  border: none;
  border-radius: 7px;
  background: transparent;
  color: var(--ht-text-5);
  font-size: 12px;
  cursor: pointer;
  white-space: nowrap;
  transition: background 0.15s ease, color 0.15s ease;
}

.tab-action:hover {
  background: var(--ht-surface-hover);
  color: var(--ht-primary);
}

</style>
