<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';

const props = withDefaults(
  defineProps<{
    /** 左侧初始占比（百分比） */
    initial?: number;
    /** 左侧最小/最大占比 */
    min?: number;
    max?: number;
    /** 同一会话内记住比例的键 */
    persistKey?: string;
  }>(),
  { initial: 50, min: 28, max: 72, persistKey: '' },
);

/** 仅保存在内存，避免任何健康数据相关的浏览器持久化。 */
const ratios = new Map<string, number>();

function initialRatio(): number {
  const saved = props.persistKey ? ratios.get(props.persistKey) : undefined;
  const value = saved ?? props.initial;
  return Math.min(props.max, Math.max(props.min, Number(value) || props.initial));
}

const ratio = ref(initialRatio());
const dragging = ref(false);
const containerRef = ref<HTMLElement | null>(null);
let startX = 0;
let startRatio = 0;

const leftStyle = computed(() => ({ width: `${ratio.value}%` }));

function clamp(value: number): number {
  return Math.min(props.max, Math.max(props.min, value));
}

function onPointerDown(event: PointerEvent): void {
  if (event.button !== 0 || !containerRef.value) return;
  dragging.value = true;
  startX = event.clientX;
  startRatio = ratio.value;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function onPointerMove(event: PointerEvent): void {
  if (!dragging.value || !containerRef.value) return;
  const width = containerRef.value.getBoundingClientRect().width;
  if (width <= 0) return;
  ratio.value = clamp(startRatio + ((event.clientX - startX) / width) * 100);
}

function onPointerUp(event: PointerEvent): void {
  if (!dragging.value) return;
  dragging.value = false;
  if (props.persistKey) ratios.set(props.persistKey, ratio.value);
  const target = event.currentTarget as HTMLElement;
  if (target.hasPointerCapture(event.pointerId)) target.releasePointerCapture(event.pointerId);
}

function reset(): void {
  ratio.value = clamp(props.initial);
  if (props.persistKey) ratios.set(props.persistKey, ratio.value);
}

onBeforeUnmount(() => {
  if (props.persistKey) ratios.set(props.persistKey, ratio.value);
});
</script>

<template>
  <div ref="containerRef" class="split-view" :class="{ dragging }">
    <div class="split-left" :style="leftStyle">
      <slot name="left" />
    </div>
    <div
      class="split-handle"
      role="separator"
      aria-orientation="vertical"
      :aria-valuenow="Math.round(ratio)"
      :aria-valuemin="min"
      :aria-valuemax="max"
      title="拖动调整左右宽度，双击恢复 50%"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointercancel="onPointerUp"
      @dblclick="reset"
    >
      <span class="grip" />
    </div>
    <div class="split-right">
      <slot name="right" />
    </div>
  </div>
</template>

<style scoped>
.split-view {
  display: flex;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

/* 只禁用拖拽手柄与拖拽过程中的文本选择（防止拖动时误选中文字）；
   两侧内容区保持可选中，便于复制报告信息与检测项目。 */
.split-handle,
.split-view.dragging {
  user-select: none;
}

.split-left,
.split-right {
  height: 100%;
  min-width: 0;
  min-height: 0;
}

.split-left {
  flex: none;
  overflow: hidden;
}

.split-right {
  flex: 1;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.split-handle {
  flex: none;
  width: 9px;
  cursor: col-resize;
  background: var(--ht-surface-muted);
  border-left: 1px solid var(--ht-border);
  border-right: 1px solid var(--ht-border);
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background 0.15s ease;
}

.split-handle:hover,
.dragging .split-handle {
  background: var(--ht-primary-weak);
}

.grip {
  width: 3px;
  height: 34px;
  border-radius: 3px;
  background: #b8c8df;
}

.split-handle:hover .grip,
.dragging .grip {
  background: var(--ht-primary);
}
</style>
