<script setup lang="ts">
import { computed } from 'vue';
import { abnormalClass, abnormalLabel } from '@/utils/format';

const props = defineProps<{ status: string }>();

const cls = computed(() => abnormalClass(props.status));
const text = computed(() => abnormalLabel(props.status));
</script>

<template>
  <span :class="cls">{{ text }}</span>
</template>
