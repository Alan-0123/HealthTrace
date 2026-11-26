import { createRouter, createWebHashHistory, type RouteRecordRaw } from 'vue-router';
import { useSessionStore } from '@/stores/session';

const routes: RouteRecordRaw[] = [
  {
    path: '/unlock',
    name: 'unlock',
    component: () => import('@/views/unlock/UnlockView.vue'),
    meta: { public: true, title: '解锁' },
  },
  {
    path: '/',
    component: () => import('@/layouts/MainLayout.vue'),
    children: [
      { path: '', redirect: '/dashboard' },
      {
        path: 'dashboard',
        name: 'dashboard',
        component: () => import('@/views/dashboard/DashboardView.vue'),
        meta: { title: '首页' },
      },
      {
        path: 'members',
        name: 'members',
        component: () => import('@/views/member/MemberView.vue'),
        meta: { title: '家庭成员' },
      },
      {
        path: 'reports',
        name: 'reports',
        component: () => import('@/views/report/ReportListView.vue'),
        meta: { title: '报告管理' },
      },
      {
        path: 'reports/:id',
        name: 'report-detail',
        component: () => import('@/views/report-detail/ReportDetailView.vue'),
        meta: { title: '报告详情' },
      },
      {
        path: 'import',
        name: 'import',
        component: () => import('@/views/report-import/ReportImportView.vue'),
        meta: { title: '报告导入' },
      },
      {
        path: 'review/:candidateId',
        name: 'report-review',
        component: () => import('@/views/report-review/ReportReviewView.vue'),
        meta: { title: '识别复核' },
      },
      {
        path: 'statistics',
        name: 'statistics',
        component: () => import('@/views/statistics/StatisticsView.vue'),
        meta: { title: '统计分析' },
      },
      {
        path: 'abnormal',
        name: 'abnormal',
        component: () => import('@/views/abnormal/AbnormalView.vue'),
        meta: { title: '异常追踪' },
      },
      {
        path: 'archive',
        name: 'archive',
        component: () => import('@/views/health-archive/ArchiveView.vue'),
        meta: { title: '健康档案' },
      },
      {
        path: 'dictionary',
        name: 'dictionary',
        component: () => import('@/views/dictionary/DictionaryView.vue'),
        meta: { title: '检查字典' },
      },
      {
        path: 'backup',
        name: 'backup',
        component: () => import('@/views/backup/BackupView.vue'),
        meta: { title: '数据备份' },
      },
      {
        path: 'settings',
        name: 'settings',
        component: () => import('@/views/settings/SettingsView.vue'),
        meta: { title: '系统设置' },
      },
    ],
  },
  { path: '/:pathMatch(.*)*', redirect: '/dashboard' },
];

const router = createRouter({
  history: createWebHashHistory(),
  routes,
});

router.beforeEach(async (to) => {
  if (to.meta.public) return true;
  const session = useSessionStore();
  if (!session.status) {
    try {
      await session.refreshStatus();
    } catch {
      return { name: 'unlock' };
    }
  }
  if (!session.unlocked) {
    return { name: 'unlock', query: { redirect: to.fullPath } };
  }
  return true;
});

export default router;
