<script setup lang="ts">
import { onBeforeUnmount, onMounted, watch } from 'vue';
import { useRouter } from 'vue-router';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { useSessionStore } from '@/stores/session';
import { dataVersion } from '@/utils/dataRefresh';
import { registerSessionExpiredHandler } from '@/utils/feedback';

const router = useRouter();
const session = useSessionStore();
let unlisten: UnlistenFn | null = null;

function goUnlock(reason: string): void {
  session.reset();
  router.replace({ name: 'unlock', query: { reason } });
}

// 成员下拉里的 reportCount 来自 session.members；任何写库后都要重取，避免只有重启才更新。
watch(dataVersion, () => {
  if (!session.unlocked) return;
  void session.loadMembers().catch(() => undefined);
});

onMounted(async () => {
  registerSessionExpiredHandler(() => goUnlock('expired'));
  try {
    await session.refreshStatus();
  } catch {
    /* 首次启动或后端不可用时保持解锁页，由页面提示处理 */
  }
  try {
    unlisten = await listen('ht://locked', () => goUnlock('idle-timeout'));
  } catch {
    /* 非 Tauri 环境（纯浏览器预览）忽略事件订阅 */
  }
});

onBeforeUnmount(() => {
  unlisten?.();
});
</script>

<template>
  <router-view />
</template>
