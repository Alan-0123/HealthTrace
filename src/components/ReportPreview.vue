<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import * as pdfjsLib from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import { save } from '@tauri-apps/plugin-dialog';
import SvgIcon from '@/components/SvgIcon.vue';
import { getReportFile, writeExportFile } from '@/api/report';
import { getCandidateFile } from '@/api/review';
import { errorMessage } from '@/api/invoke';
import { notifyError, notifySuccess } from '@/utils/feedback';

pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;

const props = defineProps<{
  /** 已入库报告 ID；二选一传入 */
  reportId?: string | null;
  /** 待复核候选数据 ID；二选一传入 */
  candidateId?: string | null;
  /** 复核态专用：右键菜单中可快捷添加的通用检查项目 */
  quickItems?: Array<{ id: string; name: string }>;
}>();

const emit = defineEmits<{
  (e: 'quick-add', payload: { id: string; name: string; pageNo: number }): void;
}>();

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 4;
const FIT_PADDING = 28;
const MIN_VISIBLE = 72;
const PDF_MAX_SIDE = 6000;

const loading = ref(false);
const errorText = ref('');
const kind = ref<'pdf' | 'image' | 'none'>('none');
const imageUrl = ref('');
const fileName = ref('');
const pageCount = ref(0);
const pageNo = ref(1);
const zoom = ref(1);
const baseWidth = ref(0);
const baseHeight = ref(0);
const offsetX = ref(0);
const offsetY = ref(0);
const dragging = ref(false);
const sourceBase64 = ref('');
const savingSource = ref(false);
const contextMenu = ref({ visible: false, x: 0, y: 0 });

const stageRef = ref<HTMLDivElement | null>(null);
const canvasRef = ref<HTMLCanvasElement | null>(null);
const contextMenuRef = ref<HTMLElement | null>(null);

let pdfDoc: pdfjsLib.PDFDocumentProxy | null = null;
let renderTask: { cancel: () => void; promise: Promise<unknown> } | null = null;
let renderTimer: ReturnType<typeof setTimeout> | null = null;
let resizeObserver: ResizeObserver | null = null;
let dragStart: { x: number; y: number; offsetX: number; offsetY: number } | null = null;

const contentWidth = computed(() => Math.max(1, baseWidth.value * zoom.value));
const contentHeight = computed(() => Math.max(1, baseHeight.value * zoom.value));
const canInteract = computed(
  () => (kind.value === 'pdf' || kind.value === 'image') && !loading.value && !errorText.value,
);
const contentStyle = computed(() => ({
  width: `${contentWidth.value}px`,
  height: `${contentHeight.value}px`,
  transform: `translate3d(${offsetX.value}px, ${offsetY.value}px, 0)`,
}));

const sourceExtension = computed(() => {
  const lower = fileName.value.toLowerCase();
  const match = lower.match(/\.([a-z0-9]+)$/);
  if (match && ['pdf', 'png', 'jpg', 'jpeg'].includes(match[1])) {
    return match[1] === 'jpeg' ? 'jpg' : match[1];
  }
  return kind.value === 'pdf' ? 'pdf' : 'png';
});

const sourceBaseName = computed(() =>
  fileName.value.replace(/\.[^.]+$/, '').trim() || '原始报告',
);

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function decodeBase64(value: string): Uint8Array {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function clearRenderTimer(): void {
  if (renderTimer) {
    clearTimeout(renderTimer);
    renderTimer = null;
  }
}

function cancelRenderTask(): void {
  if (!renderTask) return;
  try {
    renderTask.cancel();
  } catch {
    /* 忽略取消异常 */
  }
  renderTask = null;
}

function clampOffset(): void {
  const stage = stageRef.value;
  if (!stage) return;
  const stageWidth = stage.clientWidth;
  const stageHeight = stage.clientHeight;
  if (!stageWidth || !stageHeight) return;

  // 内容小于视口时完整留在视口内；大于视口时至少保留 MIN_VISIBLE 像素可见。
  const minX = contentWidth.value <= stageWidth ? 0 : MIN_VISIBLE - contentWidth.value;
  const maxX = contentWidth.value <= stageWidth ? stageWidth - contentWidth.value : stageWidth - MIN_VISIBLE;
  const minY = contentHeight.value <= stageHeight ? 0 : MIN_VISIBLE - contentHeight.value;
  const maxY =
    contentHeight.value <= stageHeight ? stageHeight - contentHeight.value : stageHeight - MIN_VISIBLE;

  offsetX.value = clamp(offsetX.value, minX, maxX);
  offsetY.value = clamp(offsetY.value, minY, maxY);
}

function fitView(): void {
  const stage = stageRef.value;
  if (!stage || baseWidth.value <= 0 || baseHeight.value <= 0) return;

  const availableWidth = Math.max(1, stage.clientWidth - FIT_PADDING * 2);
  const availableHeight = Math.max(1, stage.clientHeight - FIT_PADDING * 2);
  const fitScale = Math.min(
    availableWidth / baseWidth.value,
    availableHeight / baseHeight.value,
    1,
  );
  zoom.value = clamp(fitScale, MIN_ZOOM, MAX_ZOOM);

  const displayWidth = baseWidth.value * zoom.value;
  const displayHeight = baseHeight.value * zoom.value;
  offsetX.value = (stage.clientWidth - displayWidth) / 2;
  offsetY.value = (stage.clientHeight - displayHeight) / 2;
  clampOffset();
}

function reset(): void {
  clearRenderTimer();
  cancelRenderTask();
  if (imageUrl.value) {
    URL.revokeObjectURL(imageUrl.value);
    imageUrl.value = '';
  }
  pdfDoc?.destroy();
  pdfDoc = null;
  kind.value = 'none';
  pageCount.value = 0;
  pageNo.value = 1;
  zoom.value = 1;
  baseWidth.value = 0;
  baseHeight.value = 0;
  offsetX.value = 0;
  offsetY.value = 0;
  dragging.value = false;
  dragStart = null;
  fileName.value = '';
  errorText.value = '';
  sourceBase64.value = '';
  savingSource.value = false;
  contextMenu.value.visible = false;
}

function scheduleRender(delay = 90): void {
  clearRenderTimer();
  if (delay <= 0) {
    void renderPage(pageNo.value);
    return;
  }
  renderTimer = setTimeout(() => {
    renderTimer = null;
    void renderPage(pageNo.value);
  }, delay);
}

async function renderPage(target: number): Promise<void> {
  if (!pdfDoc || !canvasRef.value) return;
  const page = await pdfDoc.getPage(target);
  const base = page.getViewport({ scale: 1 });
  baseWidth.value = base.width;
  baseHeight.value = base.height;

  // 用 DPR 渲染保证缩放后清晰；对超大画布设上限，避免内存占用失控。
  const dpr = window.devicePixelRatio || 1;
  let renderScale = zoom.value * dpr;
  const longestSide = Math.max(base.width, base.height);
  if (longestSide * renderScale > PDF_MAX_SIDE) {
    renderScale = Math.max(0.5, PDF_MAX_SIDE / longestSide);
  }
  const viewport = page.getViewport({ scale: renderScale });

  const canvas = canvasRef.value;
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  canvas.width = Math.max(1, Math.floor(viewport.width));
  canvas.height = Math.max(1, Math.floor(viewport.height));

  cancelRenderTask();
  // pdf.js 5.x 使用 canvas，4.x 使用 canvasContext，同时提供以兼容两种签名。
  const params = { canvasContext: ctx, viewport, canvas } as unknown as Parameters<
    typeof page.render
  >[0];
  renderTask = page.render(params) as unknown as {
    cancel: () => void;
    promise: Promise<unknown>;
  };
  try {
    await renderTask.promise;
  } catch {
    /* 翻页或快速缩放时主动取消渲染属正常情况 */
  } finally {
    renderTask = null;
  }
  clampOffset();
}

function zoomTo(nextZoom: number, pointX: number, pointY: number): void {
  const target = clamp(Number(nextZoom.toFixed(3)), MIN_ZOOM, MAX_ZOOM);
  if (Math.abs(target - zoom.value) < 0.001) return;
  const ratio = target / zoom.value;
  const nextOffsetX = pointX - (pointX - offsetX.value) * ratio;
  const nextOffsetY = pointY - (pointY - offsetY.value) * ratio;
  zoom.value = target;
  offsetX.value = nextOffsetX;
  offsetY.value = nextOffsetY;
  clampOffset();
}

function zoomAtCenter(nextZoom: number): void {
  const stage = stageRef.value;
  if (!stage) return;
  zoomTo(nextZoom, stage.clientWidth / 2, stage.clientHeight / 2);
}

function onWheel(event: WheelEvent): void {
  closeContextMenu();
  if (!canInteract.value) return;
  const stage = stageRef.value;
  if (!stage) return;
  const rect = stage.getBoundingClientRect();
  const delta = event.deltaMode === 1 ? event.deltaY * 16 : event.deltaY;
  const factor = Math.exp(-delta * 0.0015);
  zoomTo(zoom.value * factor, event.clientX - rect.left, event.clientY - rect.top);
  if (kind.value === 'pdf') scheduleRender();
}

function onPointerDown(event: PointerEvent): void {
  closeContextMenu();
  if (!canInteract.value || event.button !== 0) return;
  dragging.value = true;
  dragStart = {
    x: event.clientX,
    y: event.clientY,
    offsetX: offsetX.value,
    offsetY: offsetY.value,
  };
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function onPointerMove(event: PointerEvent): void {
  if (!dragging.value || !dragStart) return;
  offsetX.value = dragStart.offsetX + (event.clientX - dragStart.x);
  offsetY.value = dragStart.offsetY + (event.clientY - dragStart.y);
  clampOffset();
}

function onPointerUp(event: PointerEvent): void {
  if (!dragging.value) return;
  dragging.value = false;
  dragStart = null;
  const target = event.currentTarget as HTMLElement;
  if (target.hasPointerCapture(event.pointerId)) {
    target.releasePointerCapture(event.pointerId);
  }
}

function onImageLoad(event: Event): void {
  if (kind.value !== 'image') return;
  const image = event.target as HTMLImageElement;
  if (!image.naturalWidth || !image.naturalHeight) return;
  baseWidth.value = image.naturalWidth;
  baseHeight.value = image.naturalHeight;
  fitView();
}

function closeContextMenu(): void {
  contextMenu.value.visible = false;
}

function onEscape(event: KeyboardEvent): void {
  if (event.key === 'Escape') closeContextMenu();
}

function onContextMenu(event: MouseEvent): void {
  event.preventDefault();
  if (!canInteract.value) return;

  // 先测量真实菜单尺寸，再用视口坐标定位；position:fixed 不受预览容器滚动/裁剪影响。
  const menu = contextMenuRef.value;
  const width = menu?.offsetWidth || 190;
  const height = menu?.offsetHeight || 116;
  const gap = 6;
  const maxX = Math.max(gap, window.innerWidth - width - gap);
  const maxY = Math.max(gap, window.innerHeight - height - gap);

  contextMenu.value = {
    visible: true,
    x: clamp(event.clientX + 4, gap, maxX),
    y: clamp(event.clientY + 4, gap, maxY),
  };
}

function onQuickAdd(item: { id: string; name: string }): void {
  closeContextMenu();
  emit('quick-add', { ...item, pageNo: pageNo.value });
}

async function saveOriginalFile(): Promise<void> {
  closeContextMenu();
  if (!canInteract.value || !sourceBase64.value) {
    notifyError(new Error('原始文件尚未加载，无法另存。'));
    return;
  }
  const ext = sourceExtension.value;
  const target = await save({
    title: '另存原始报告文件',
    defaultPath: `${sourceBaseName.value}.${ext}`,
    filters: [
      {
        name: ext === 'pdf' ? 'PDF 文件' : '图片文件',
        extensions: [ext],
      },
    ],
  });
  if (!target) return;
  savingSource.value = true;
  try {
    await writeExportFile(target, sourceBase64.value);
    notifySuccess('原始报告文件已另存。');
  } catch (err) {
    notifyError(err);
  } finally {
    savingSource.value = false;
  }
}

async function saveCurrentPagePng(): Promise<void> {
  closeContextMenu();
  const canvas = canvasRef.value;
  if (!canvas) return;
  const dataUrl = canvas.toDataURL('image/png');
  const dataBase64 = dataUrl.slice(dataUrl.indexOf(',') + 1);
  const target = await save({
    title: '另存当前页为 PNG',
    defaultPath: `${sourceBaseName.value}_第${pageNo.value}页.png`,
    filters: [{ name: 'PNG 图片', extensions: ['png'] }],
  });
  if (!target) return;
  savingSource.value = true;
  try {
    await writeExportFile(target, dataBase64);
    notifySuccess('当前页已另存为 PNG。');
  } catch (err) {
    notifyError(err);
  } finally {
    savingSource.value = false;
  }
}

async function copyCurrentImage(): Promise<void> {
  closeContextMenu();
  try {
    if (!navigator.clipboard?.write || typeof ClipboardItem === 'undefined') {
      throw new Error('当前环境不支持复制图像。');
    }
    let blob: Blob | null = null;
    if (kind.value === 'pdf' && canvasRef.value) {
      blob = await new Promise<Blob | null>((resolve) =>
        canvasRef.value?.toBlob(resolve, 'image/png'),
      );
    } else if (imageUrl.value) {
      const response = await fetch(imageUrl.value);
      blob = await response.blob();
    }
    if (!blob) throw new Error('图像尚未渲染完成，请稍后重试。');
    await navigator.clipboard.write([new ClipboardItem({ [blob.type || 'image/png']: blob })]);
    notifySuccess('图像已复制。');
  } catch (err) {
    notifyError(err);
  }
}

async function load(): Promise<void> {
  reset();
  if (!props.reportId && !props.candidateId) return;
  loading.value = true;
  try {
    const payload = props.reportId
      ? await getReportFile(props.reportId)
      : await getCandidateFile(props.candidateId as string);
    fileName.value = payload.filename;
    sourceBase64.value = payload.dataBase64;
    const bytes = decodeBase64(payload.dataBase64);
    if (payload.fileType === 'pdf') {
      pdfDoc = await pdfjsLib.getDocument({ data: bytes }).promise;
      pageCount.value = pdfDoc.numPages;
      pageNo.value = 1;
      kind.value = 'pdf';
      await nextTick();
      fitView();
      await renderPage(1);
    } else {
      const mime = payload.filename.toLowerCase().endsWith('.png') ? 'image/png' : 'image/jpeg';
      imageUrl.value = URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer], { type: mime }));
      kind.value = 'image';
    }
  } catch (err) {
    errorText.value = errorMessage(err);
  } finally {
    loading.value = false;
  }
}

async function goPage(delta: number): Promise<void> {
  const next = clamp(pageNo.value + delta, 1, pageCount.value || 1);
  if (next === pageNo.value) return;
  clearRenderTimer();
  pageNo.value = next;
  await renderPage(next);
}

function changeZoom(delta: number): void {
  zoomAtCenter(zoom.value + delta);
  if (kind.value === 'pdf') scheduleRender(40);
}

function resetZoom(): void {
  fitView();
  if (kind.value === 'pdf') scheduleRender(0);
}

watch(() => [props.reportId, props.candidateId], load, { immediate: true });

function onDocumentPointerDown(event: PointerEvent): void {
  const target = event.target as Node | null;
  if (target && contextMenuRef.value?.contains(target)) return;
  closeContextMenu();
}

onMounted(() => {
  document.addEventListener('pointerdown', onDocumentPointerDown);
  document.addEventListener('keydown', onEscape);
  window.addEventListener('blur', closeContextMenu);
  window.addEventListener('resize', closeContextMenu);
  if (!stageRef.value || typeof ResizeObserver === 'undefined') return;
  resizeObserver = new ResizeObserver(() => clampOffset());
  resizeObserver.observe(stageRef.value);
});

onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onDocumentPointerDown);
  document.removeEventListener('keydown', onEscape);
  window.removeEventListener('blur', closeContextMenu);
  window.removeEventListener('resize', closeContextMenu);
  resizeObserver?.disconnect();
  resizeObserver = null;
  reset();
});

defineExpose({ reload: load });
</script>

<template>
  <div class="preview" @contextmenu.prevent="onContextMenu">
    <div class="toolbar">
      <span class="filename" :title="fileName">{{ fileName || '原始报告' }}</span>
      <div class="tools">
        <template v-if="kind === 'pdf'">
          <el-button text size="small" :disabled="pageNo <= 1" @click="goPage(-1)">
            <SvgIcon name="chevron-left" :size="15" />
          </el-button>
          <span class="page ht-num">{{ pageNo }} / {{ pageCount || '—' }}</span>
          <el-button text size="small" :disabled="pageNo >= pageCount" @click="goPage(1)">
            <SvgIcon name="chevron-right" :size="15" />
          </el-button>
        </template>
        <el-button
          text
          size="small"
          :disabled="!canInteract || savingSource"
          @click="saveOriginalFile"
        >
          <SvgIcon name="download" :size="14" style="margin-right: 4px" />另存原件
        </el-button>
        <el-button text size="small" :disabled="!canInteract" @click="changeZoom(-0.2)">－</el-button>
        <span class="zoom ht-num">{{ Math.round(zoom * 100) }}%</span>
        <el-button text size="small" :disabled="!canInteract" @click="changeZoom(0.2)">＋</el-button>
        <el-button text size="small" :disabled="!canInteract" @click="resetZoom">适应窗口</el-button>
      </div>
    </div>

    <div
      ref="stageRef"
      class="stage"
      :class="{ dragging }"
      @wheel.prevent="onWheel"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointercancel="onPointerUp"
      @dblclick="resetZoom"
    >
      <div v-if="loading" class="hint">正在内存中解密并渲染…</div>
      <div v-else-if="errorText" class="hint error">{{ errorText }}</div>
      <div v-else-if="kind === 'none'" class="hint">该报告暂无关联的原始文件。</div>

      <div
        v-show="(kind === 'pdf' || kind === 'image') && !loading && !errorText"
        class="content"
        :class="{ dragging }"
        :style="contentStyle"
      >
        <canvas v-show="kind === 'pdf'" ref="canvasRef" class="canvas" />
        <img
          v-if="kind === 'image'"
          :src="imageUrl"
          class="image"
          draggable="false"
          alt="报告预览"
          @load="onImageLoad"
        />
      </div>
    </div>

    <div class="foot">
      <SvgIcon name="info" :size="13" color="#8492A6" />
      滚轮缩放 · 拖拽移动 · 双击适应窗口 · 右键快捷添加项目 / 另存原件。缩放仅作用于显示层，原始文件内容不变。
    </div>
  </div>

  <Teleport to="body">
    <div
      ref="contextMenuRef"
      class="context-menu"
      :class="{ visible: contextMenu.visible }"
      :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }"
      @pointerdown.stop
      @click.stop
      @contextmenu.prevent.stop
    >
      <template v-if="candidateId && props.quickItems?.length">
        <div class="menu-label">快捷添加项目（第 {{ pageNo }} 页）</div>
        <button
          v-for="item in props.quickItems"
          :key="item.id"
          type="button"
          @click="onQuickAdd(item)"
        >
          {{ item.name }}
        </button>
        <div class="menu-sep"></div>
      </template>
      <button type="button" :disabled="savingSource" @click="saveOriginalFile">
        另存原始{{ kind === 'pdf' ? ' PDF' : '图片' }}
      </button>
      <button v-if="kind === 'pdf'" type="button" :disabled="savingSource" @click="saveCurrentPagePng">
        另存当前页为 PNG
      </button>
      <button type="button" @click="copyCurrentImage">复制图像</button>
    </div>
  </Teleport>
</template>

<style scoped>
.preview {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 320px;
}

.toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 10px;
  border-bottom: 1px solid var(--ht-border);
  background: var(--ht-surface-accent);
}

.filename {
  font-size: 12.5px;
  color: var(--ht-text-3);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 46%;
}

.tools {
  display: flex;
  align-items: center;
  gap: 2px;
}

.page,
.zoom {
  font-size: 12px;
  color: var(--ht-text-3);
  min-width: 46px;
  text-align: center;
}

.stage {
  position: relative;
  flex: 1;
  overflow: hidden;
  background: var(--ht-surface-muted);
  min-height: 240px;
  user-select: none;
  touch-action: none;
  cursor: grab;
}

.stage.dragging {
  cursor: grabbing;
}

.content {
  position: absolute;
  left: 0;
  top: 0;
  overflow: hidden;
  transform-origin: 0 0;
  box-shadow: 0 2px 12px rgba(38, 52, 69, 0.14);
  background: var(--ht-card);
  will-change: transform;
}

.content.dragging {
  cursor: grabbing;
}

.canvas,
.image {
  display: block;
  width: 100%;
  height: 100%;
}

.image {
  object-fit: contain;
}

.hint {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ht-text-2);
  font-size: 13px;
  text-align: center;
  padding: 40px 20px;
  line-height: 1.7;
}

.hint.error {
  color: var(--ht-danger);
}

.context-menu {
  position: fixed;
  z-index: 3000;
  min-width: 182px;
  padding: 5px;
  border: 1px solid var(--ht-border);
  border-radius: 9px;
  background: var(--ht-card);
  box-shadow: 0 8px 24px rgba(38, 52, 69, 0.16);
  visibility: hidden;
  opacity: 0;
  pointer-events: none;
  transform: translate3d(0, 3px, 0) scale(0.98);
  transform-origin: top left;
  transition: opacity 0.12s ease, transform 0.12s ease, visibility 0s linear 0.12s;
  will-change: opacity, transform;
}

.context-menu.visible {
  visibility: visible;
  opacity: 1;
  pointer-events: auto;
  transform: translate3d(0, 0, 0) scale(1);
  transition: opacity 0.12s ease, transform 0.12s ease, visibility 0s;
}

.context-menu button {
  display: block;
  width: 100%;
  padding: 8px 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ht-text);
  font-size: 12.5px;
  text-align: left;
  cursor: pointer;
}

.context-menu button:hover:not(:disabled) {
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
}

.context-menu button:disabled {
  color: var(--ht-text-2);
  cursor: default;
}

.menu-label {
  padding: 5px 10px 4px;
  font-size: 11px;
  color: var(--ht-text-3);
  font-weight: 600;
}

.menu-sep {
  height: 1px;
  margin: 4px 2px;
  background: var(--ht-border);
}

.foot {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 12px;
  border-top: 1px solid var(--ht-border);
  font-size: 11.5px;
  color: var(--ht-text-3);
  background: var(--ht-surface-accent);
}
</style>
