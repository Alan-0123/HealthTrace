import { ref } from 'vue';

/**
 * 跨组件的标签关闭指令。
 *
 * 场景：复核页确认保存 / 丢弃后，该候选已终结，对应标签应一并关闭，
 * 否则标签栏会残留一个指向已失效候选的「识别复核」标签。
 *
 * 页面只需调用 `requestCloseTab(route.path)`，`NavTabs` 监听后删除该标签；
 * 指令为一次性，消费后自动清空，避免误删后续同名标签。
 */
export const pendingClosePath = ref<string | null>(null);

/** 请求关闭指定路径的标签（由 NavTabs 消费）。 */
export function requestCloseTab(path: string): void {
  pendingClosePath.value = path;
}
