<script setup lang="ts">
import SvgIcon from '@/components/SvgIcon.vue';

withDefaults(
  defineProps<{
    label: string;
    value: number | string;
    hint?: string;
    icon?: string;
    tone?: 'primary' | 'normal' | 'high' | 'low' | 'neutral';
  }>(),
  { tone: 'primary', icon: 'file', hint: '' },
);
</script>

<template>
  <div class="stat" :class="`tone-${tone}`">
    <div class="head">
      <span class="label">{{ label }}</span>
      <span class="icon"><SvgIcon :name="icon" :size="16" /></span>
    </div>
    <div class="value ht-num">{{ value }}</div>
    <div v-if="hint" class="hint">{{ hint }}</div>
  </div>
</template>

<style scoped>
.stat {
  background: var(--ht-card);
  border: 1px solid var(--ht-border);
  border-radius: var(--ht-radius);
  padding: 16px 18px;
  box-shadow: var(--ht-shadow);
  min-width: 0;
}

.head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
}

.label {
  font-size: 12.5px;
  color: var(--ht-text-2);
}

.icon {
  width: 26px;
  height: 26px;
  border-radius: 7px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
}

.value {
  font-size: 26px;
  font-weight: 600;
  line-height: 1.15;
  letter-spacing: 0.5px;
}

.hint {
  margin-top: 6px;
  font-size: 11.5px;
  color: var(--ht-text-4);
}

.tone-normal .icon {
  background: var(--ht-normal-weak);
  color: var(--ht-normal);
}
.tone-normal .value {
  color: var(--ht-normal);
}
.tone-high .icon {
  background: var(--ht-high-weak);
  color: var(--ht-high);
}
.tone-high .value {
  color: var(--ht-high);
}
.tone-low .icon {
  background: var(--ht-low-weak);
  color: var(--ht-low);
}
.tone-low .value {
  color: var(--ht-low);
}
.tone-neutral .icon {
  background: var(--ht-surface-muted);
  color: var(--ht-text-3);
}
</style>
