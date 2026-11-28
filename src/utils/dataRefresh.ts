import { ref } from 'vue';

/**
 * 全局数据版本号：任何会改变业务数据的命令成功后都会递增。
 *
 * 各页面 watch 该版本号重新拉取统计/列表；成员列表由 App 统一刷新。
 * 这样避免每个写操作都去通知所有页面，也避免组件只在 onMounted 读取导致陈旧。
 */
export const dataVersion = ref(0);

export function bumpDataVersion(): void {
  dataVersion.value += 1;
}
