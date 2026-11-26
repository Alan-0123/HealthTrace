<script setup lang="ts">
import { onBeforeUnmount, onMounted } from 'vue';
import { useRouter } from 'vue-router';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { useSessionStore } from '@/stores/session';
import { registerSessionExpiredHandler } from '@/utils/feedback';

const router = useRouter();
const session = useSessionStore();
let unlisten: UnlistenFn | null = null;

function goUnlock(reason: string): void {
  session.reset();
  router.replace({ name: 'unlock', query: { reason } });
}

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
