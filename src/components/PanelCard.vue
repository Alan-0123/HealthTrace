<script setup lang="ts">
import { ElCollapseTransition } from 'element-plus';
import SvgIcon from '@/components/SvgIcon.vue';

const props = defineProps<{
  title: string;
  subtitle?: string;
  dense?: boolean;
  /** 是否显示右上角折叠按钮。 */
  collapsible?: boolean;
  /** 折叠状态（配合 v-model:collapsed 使用）。 */
  collapsed?: boolean;
}>();

const emit = defineEmits<{ (e: 'update:collapsed', value: boolean): void }>();

const isCollapsed = () => Boolean(props.collapsible && props.collapsed);

function toggle(): void {
  emit('update:collapsed', !isCollapsed());
}
</script>

<template>
  <section class="panel" :class="{ dense, collapsed: isCollapsed() }">
    <header class="panel-head">
      <div class="titles">
        <h3>{{ title }}</h3>
        <p v-if="subtitle">{{ subtitle }}</p>
      </div>
      <div class="extra">
        <slot name="extra" />
        <button
          v-if="collapsible"
          type="button"
          class="panel-toggle"
          :title="isCollapsed() ? '展开' : '收起'"
          :aria-expanded="!isCollapsed()"
          @click="toggle"
        >
          <SvgIcon
            name="chevron-down"
            :size="15"
            class="toggle-icon"
            :class="{ flipped: !isCollapsed() }"
          />
        </button>
      </div>
    </header>
    <el-collapse-transition>
      <div v-show="!isCollapsed()" class="panel-body">
        <slot />
      </div>
    </el-collapse-transition>
  </section>
</template>

<style scoped>
.panel {
  background: var(--ht-card);
  border: 1px solid var(--ht-border);
  border-radius: var(--ht-radius);
  box-shadow: var(--ht-shadow);
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.panel-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 16px 18px 12px;
}

.panel.collapsed .panel-head {
  padding-bottom: 16px;
}

.titles h3 {
  margin: 0;
  font-size: 14.5px;
  font-weight: 600;
}

.titles p {
  margin: 3px 0 0;
  font-size: 12px;
  color: var(--ht-text-2);
}

.extra {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}

.panel-toggle {
  width: 24px;
  height: 24px;
  padding: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid transparent;
  border-radius: 7px;
  background: transparent;
  color: var(--ht-text-5);
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.panel-toggle:hover {
  background: var(--ht-surface-hover);
  color: var(--ht-primary);
}

.toggle-icon {
  transition: transform 0.2s ease;
}

.toggle-icon.flipped {
  transform: rotate(180deg);
}

.panel-body {
  padding: 0 18px 18px;
  flex: 1;
  min-width: 0;
  /* flex 子项的自动最小高度会顶住折叠动画的 max-height:0，必须显式归零 */
  min-height: 0;
}

.dense .panel-body {
  padding: 0 12px 12px;
}
</style>
