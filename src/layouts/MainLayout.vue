<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { ElMessageBox } from 'element-plus';
import SvgIcon from '@/components/SvgIcon.vue';
import NavTabs from '@/components/NavTabs.vue';
import { useSessionStore } from '@/stores/session';
import { getPendingCandidates } from '@/api/review';
import { dataVersion } from '@/utils/dataRefresh';
import { notifyError } from '@/utils/feedback';

const router = useRouter();
const route = useRoute();
const session = useSessionStore();

const keyword = ref('');
const pendingCount = ref(0);
const ALL = '__all__';

/** 侧边栏折叠状态：localStorage 记忆，跨启动保持。 */
const COLLAPSE_KEY = 'healthtrace.sidebar.collapsed';
const collapsed = ref(false);

function readCollapsed(): boolean {
  try {
    return localStorage.getItem(COLLAPSE_KEY) === '1';
  } catch {
    return false;
  }
}

collapsed.value = readCollapsed();

watch(collapsed, (value) => {
  try {
    localStorage.setItem(COLLAPSE_KEY, value ? '1' : '0');
  } catch {
    /* 存储不可用时仅本次会话生效 */
  }
});

function toggleSidebar(): void {
  collapsed.value = !collapsed.value;
}

/**
 * 内容区实际可用宽度（CSS 像素）。
 * 观察 .main 而不是 .content：内容区滚动条的出现/消失会改变 clientWidth，
 * 若据此切换断点会造成 ResizeObserver 反复触发（表现为空屏/卡死）。
 * 断点带回差，避免在阈值附近来回抖动。
 */
const layoutRef = ref<HTMLElement | null>(null);
let resizeObserver: ResizeObserver | null = null;
const compact = ref(false);
const narrow = ref(false);
const tiny = ref(false);

function measureContent(): void {
  const el = layoutRef.value;
  if (!el) return;
  const width = el.clientWidth;
  compact.value = compact.value ? width < 1360 : width < 1320;
  narrow.value = narrow.value ? width < 1080 : width < 1040;
  tiny.value = tiny.value ? width < 800 : width < 760;
}

function scheduleMeasure(): void {
  void nextTick(() => requestAnimationFrame(measureContent));
}

const widthClasses = computed(() => ({
  'ht-compact': compact.value,
  'ht-narrow': narrow.value,
  'ht-tiny': tiny.value,
}));

const navItems = [
  { name: 'dashboard', path: '/dashboard', label: '首页', icon: 'home' },
  { name: 'members', path: '/members', label: '家庭成员', icon: 'users' },
  { name: 'reports', path: '/reports', label: '报告管理', icon: 'file' },
  { name: 'import', path: '/import', label: '报告导入', icon: 'upload' },
  { name: 'statistics', path: '/statistics', label: '统计分析', icon: 'chart' },
  { name: 'abnormal', path: '/abnormal', label: '异常追踪', icon: 'alert' },
  { name: 'archive', path: '/archive', label: '健康档案', icon: 'archive' },
  { name: 'dictionary', path: '/dictionary', label: '检查字典', icon: 'pulse' },
  { name: 'backup', path: '/backup', label: '数据备份', icon: 'database' },
  { name: 'settings', path: '/settings', label: '系统设置', icon: 'settings' },
];

const memberValue = computed({
  get: () => session.currentMemberId || ALL,
  set: (value: string) => {
    session.setCurrentMember(value === ALL ? '' : value);
  },
});

const pageTitle = computed(() => String(route.meta.title ?? '康迹 HealthTrace'));

async function loadPending(): Promise<void> {
  try {
    const list = await getPendingCandidates(null);
    pendingCount.value = list.length;
  } catch {
    pendingCount.value = 0;
  }
}

async function handleLock(): Promise<void> {
  try {
    await ElMessageBox.confirm(
      '锁定后将关闭数据库连接并清除内存中的密钥，需要重新输入主密码才能继续使用。',
      '锁定应用',
      { confirmButtonText: '立即锁定', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  try {
    await session.lock();
    await router.replace({ name: 'unlock' });
  } catch (err) {
    notifyError(err);
  }
}

function submitSearch(): void {
  const value = keyword.value.trim();
  router.push({ name: 'reports', query: value ? { q: value } : {} });
}

function goImport(): void {
  router.push({ name: 'import' });
}

function onWindowFocus(): void {
  void loadPending();
  if (session.unlocked) void session.loadMembers().catch(() => undefined);
}

function onVisibilityChange(): void {
  if (document.visibilityState === 'visible') onWindowFocus();
}

onMounted(async () => {
  measureContent();
  if (layoutRef.value) {
    resizeObserver = new ResizeObserver(measureContent);
    resizeObserver.observe(layoutRef.value);
  }
  window.addEventListener('resize', measureContent);
  window.addEventListener('ht-ui-scale-change', scheduleMeasure);
  window.addEventListener('focus', onWindowFocus);
  document.addEventListener('visibilitychange', onVisibilityChange);
  await loadPending();
});

onUnmounted(() => {
  resizeObserver?.disconnect();
  window.removeEventListener('resize', measureContent);
  window.removeEventListener('ht-ui-scale-change', scheduleMeasure);
  window.removeEventListener('focus', onWindowFocus);
  document.removeEventListener('visibilitychange', onVisibilityChange);
});

watch(
  () => route.fullPath,
  () => {
    loadPending();
  },
);

watch(dataVersion, () => {
  void loadPending();
});
</script>

<template>
  <div class="shell" :class="[{ collapsed }, widthClasses]">
    <aside class="sidebar">
      <div class="brand">
        <div class="brand-logo">
          <SvgIcon name="pulse" :size="30" color="#ffffff" />
        </div>
        <div class="brand-text">
          <strong>康迹</strong>
          <span>HealthTrace</span>
        </div>
      </div>

      <nav class="nav">
        <el-tooltip
          v-for="item in navItems"
          :key="item.name"
          :content="item.label"
          placement="right"
          :disabled="!collapsed"
          :show-after="120"
        >
          <router-link
            :to="item.path"
            class="nav-item"
            :class="{ active: route.name === item.name || String(route.name).startsWith(`${item.name}-`) }"
          >
            <SvgIcon :name="item.icon" :size="18" />
            <span class="nav-label">{{ item.label }}</span>
            <span v-if="item.name === 'import' && pendingCount > 0" class="badge">{{
              pendingCount
            }}</span>
            <span
              v-if="item.name === 'import' && pendingCount > 0"
              class="badge-dot"
              :title="`${pendingCount} 条待复核`"
            />
          </router-link>
        </el-tooltip>
      </nav>

      <div class="sidebar-foot">
        <div class="secure">
          <SvgIcon name="shield" :size="15" color="#2ba471" />
          <span class="foot-text">本地加密 · 完全离线</span>
        </div>
        <div class="foot-row">
          <span class="ver">v{{ session.status?.appVersion ?? '1.0.0' }}</span>
          <el-tooltip :content="collapsed ? '展开菜单' : '收起菜单'" placement="right" :show-after="120">
            <button class="collapse-btn" type="button" @click="toggleSidebar">
              <SvgIcon :name="collapsed ? 'chevron-right' : 'chevron-left'" :size="16" />
            </button>
          </el-tooltip>
        </div>
      </div>
    </aside>

    <div ref="layoutRef" class="main">
      <header class="topbar">
        <div class="topbar-left">
          <h2 class="page-name">{{ pageTitle }}</h2>
          <el-select
            v-model="memberValue"
            class="member-select"
            placeholder="选择家庭成员"
            size="default"
          >
            <el-option :value="ALL" label="全家庭视图">
              <div class="opt">
                <SvgIcon name="users" :size="15" />
                <span>全家庭视图</span>
              </div>
            </el-option>
            <el-option
              v-for="member in session.members"
              :key="member.id"
              :value="member.id"
              :label="member.name"
            >
              <div class="opt">
                <SvgIcon name="user" :size="15" />
                <span>{{ member.name }}</span>
                <em>{{ member.reportCount }} 份报告</em>
              </div>
            </el-option>
          </el-select>
        </div>

        <div class="topbar-right">
          <el-input
            v-model="keyword"
            class="search"
            placeholder="搜索报告名称、医院或个人"
            clearable
            @keyup.enter="submitSearch"
          >
            <template #prefix>
              <SvgIcon name="search" :size="15" color="#8492A6" />
            </template>
          </el-input>

          <el-tooltip content="待复核的识别结果" placement="bottom">
            <el-button class="icon-btn" text @click="goImport">
              <SvgIcon name="bell" :size="18" />
              <span v-if="pendingCount > 0" class="dot">{{ pendingCount }}</span>
            </el-button>
          </el-tooltip>

          <el-tooltip content="锁定应用" placement="bottom">
            <el-button class="icon-btn" text @click="handleLock">
              <SvgIcon name="lock" :size="18" />
            </el-button>
          </el-tooltip>
        </div>
      </header>

      <NavTabs />

      <div class="content">
        <router-view v-slot="{ Component }">
          <component :is="Component" />
        </router-view>
      </div>
    </div>
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  height: 100%;
  overflow: hidden;
  background: var(--ht-bg);
}

.sidebar {
  width: 160px;
  flex: none;
  background: var(--ht-card);
  border-right: 1px solid var(--ht-border);
  display: flex;
  flex-direction: column;
  padding: 16px 12px 12px;
  overflow: hidden;
  transition: width 0.22s cubic-bezier(0.4, 0, 0.2, 1), padding 0.22s cubic-bezier(0.4, 0, 0.2, 1);
}

.shell.collapsed .sidebar {
  width: 64px;
  padding: 16px 8px 12px;
}

.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 4px 8px 18px;
  transition: padding 0.22s ease, gap 0.22s ease;
}

.shell.collapsed .brand {
  padding: 4px 0 18px;
  justify-content: center;
}

.brand-logo {
  width: 34px;
  height: 34px;
  border-radius: 10px;
  background: var(--ht-primary);
  display: flex;
  align-items: center;
  justify-content: center;
  flex: none;
}

.brand-text {
  display: flex;
  flex-direction: column;
  line-height: 1.2;
  white-space: nowrap;
  overflow: hidden;
  max-width: 140px;
  opacity: 1;
  transition: opacity 0.16s ease, max-width 0.22s ease;
}

.shell.collapsed .brand-text {
  max-width: 0;
  opacity: 0;
}

.brand-text strong {
  font-size: 15px;
  letter-spacing: 0.4px;
}

.brand-text span {
  font-size: 11px;
  color: var(--ht-text-2);
  letter-spacing: 0.6px;
}

.nav {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  overflow-y: auto;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 12px;
  border-radius: 9px;
  color: var(--ht-text-3);
  text-decoration: none;
  font-size: 13.5px;
  transition: background 0.15s ease, color 0.15s ease, padding 0.22s ease, gap 0.22s ease;
  position: relative;
  white-space: nowrap;
}

.shell.collapsed .nav-item {
  justify-content: center;
  gap: 0;
  padding: 9px 0;
}

.nav-label {
  overflow: hidden;
  max-width: 130px;
  opacity: 1;
  transition: opacity 0.14s ease, max-width 0.22s ease;
}

.shell.collapsed .nav-label {
  max-width: 0;
  opacity: 0;
}

.shell.collapsed .badge {
  display: none;
}

.badge-dot {
  display: none;
  position: absolute;
  top: 6px;
  right: 12px;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--ht-high);
  box-shadow: 0 0 0 2px var(--ht-card);
}

.shell.collapsed .badge-dot {
  display: block;
}

.nav-item:hover {
  background: var(--ht-surface-hover);
  color: var(--ht-primary);
}

.nav-item.active {
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
  font-weight: 600;
}

.badge {
  margin-left: auto;
  background: var(--ht-high);
  color: #fff;
  font-size: 11px;
  border-radius: 999px;
  padding: 0 6px;
  min-width: 18px;
  text-align: center;
  line-height: 17px;
  font-weight: 600;
}

.sidebar-foot {
  padding: 12px 8px 4px;
  border-top: 1px solid var(--ht-border);
  margin-top: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  transition: padding 0.22s ease;
}

.shell.collapsed .sidebar-foot {
  padding: 12px 0 4px;
  align-items: center;
}

.secure {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11.5px;
  color: var(--ht-normal);
  white-space: nowrap;
  overflow: hidden;
}

.foot-text {
  opacity: 1;
  transition: opacity 0.14s ease;
}

.shell.collapsed .foot-text {
  display: none;
}

.foot-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
}

.shell.collapsed .foot-row {
  justify-content: center;
}

.ver {
  font-size: 11px;
  color: var(--ht-text-4);
  white-space: nowrap;
}

.shell.collapsed .ver {
  display: none;
}

.collapse-btn {
  border: none;
  background: transparent;
  color: var(--ht-text-5);
  width: 26px;
  height: 26px;
  flex: none;
  border-radius: 7px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  margin-left: auto;
  transition: background 0.15s ease, color 0.15s ease;
}

.shell.collapsed .collapse-btn {
  margin-left: 0;
}

.collapse-btn:hover {
  background: var(--ht-surface-hover);
  color: var(--ht-primary);
}

.main {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.topbar {
  height: 58px;
  flex: none;
  background: var(--ht-card);
  border-bottom: 1px solid var(--ht-border);
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 20px;
  gap: 16px;
}

.topbar-left {
  display: flex;
  align-items: center;
  gap: 16px;
  min-width: 0;
}

.page-name {
  font-size: 15px;
  font-weight: 600;
  margin: 0;
  white-space: nowrap;
}

.member-select {
  width: 190px;
}

.opt {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
}

.opt em {
  margin-left: auto;
  font-style: normal;
  color: var(--ht-text-4);
  font-size: 11px;
}

.topbar-right {
  display: flex;
  align-items: center;
  gap: 8px;
}

.search {
  width: 268px;
}

.icon-btn {
  position: relative;
  width: 34px;
  height: 34px;
  padding: 0;
  color: var(--ht-text-3);
}

.dot {
  position: absolute;
  top: 1px;
  right: 0;
  background: var(--ht-high);
  color: #fff;
  font-size: 10px;
  line-height: 14px;
  min-width: 14px;
  border-radius: 999px;
  padding: 0 3px;
}

.content {
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  overflow-y: auto;
}

/* 内容区变窄（含侧栏展开、字号放大）：压缩顶栏，避免横向溢出 */
.shell.ht-narrow .topbar {
  padding: 0 12px;
  gap: 10px;
}

.shell.ht-narrow .member-select {
  width: 140px;
  max-width: 100%;
}

.shell.ht-tiny .page-name {
  display: none;
}

.shell.ht-tiny .search {
  width: auto;
  flex: 1 1 120px;
  min-width: 0;
}
</style>
