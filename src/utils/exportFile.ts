import { writeExportFile } from '@/api/report';
import type { ExamExportPayload, ExportFormat } from '@/types';

/** 每页行数：避免 canvas 尺寸超限，同时保证 PDF 每页可读。 */
const PAGE_ROWS = 18;

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function chunk<T>(items: T[], size: number): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < items.length; i += size) out.push(items.slice(i, i + size));
  return out;
}

function buildPageHtml(payload: ExamExportPayload, rows: string[][]): string {
  const title = payload.content === 'details' ? '检查明细' : '做过的项目';
  const widths = payload.columns.map((c) => c.width ?? 0);
  const withWidth = widths.some((w) => w > 0);
  const totalWidth = widths.reduce((sum, w) => sum + w, 0);
  // 按比例换算成百分比：既保证列边界固定，又让表格铺满页面宽度。
  const colgroup =
    withWidth && totalWidth > 0
      ? `<colgroup>${widths
          .map((w) => `<col style="width:${(((w || totalWidth / widths.length) / totalWidth) * 100).toFixed(2)}%" />`)
          .join('')}</colgroup>`
      : '';
  const head = payload.columns
    .map((c) => `<th>${escapeHtml(c.label)}</th>`)
    .join('');
  const body = rows
    .map(
      (row: string[]) =>
        `<tr>${payload.columns
          .map((_, i) => `<td>${escapeHtml(row[i] ?? '')}</td>`)
          .join('')}</tr>`,
    )
    .join('');
  return `
    <div style="width:1160px;background:#ffffff;color:#1f2937;padding:28px 32px;font-family:'Microsoft YaHei','Segoe UI',sans-serif;">
      <div style="font-size:20px;font-weight:700;margin-bottom:6px;">康迹 HealthTrace · ${title}</div>
      <div style="font-size:12px;color:#6b7280;margin-bottom:16px;">生成时间：${new Date().toLocaleString('zh-CN')} · 本页 ${rows.length} 条记录</div>
      <table style="width:100%;border-collapse:collapse;font-size:11.5px;${withWidth ? 'table-layout:fixed;' : ''}">
        ${colgroup}
        <thead><tr>${head}</tr></thead>
        <tbody>${body}</tbody>
      </table>
      <style>
        .ht-export-page th,.ht-export-page td{border:1px solid #d1d5db;padding:5px 7px;text-align:left;word-break:break-all;white-space:pre-line;vertical-align:top;}
        .ht-export-page th{background:#eef2f7;font-weight:600;}
        .ht-export-page tr:nth-child(even) td{background:#fafbfc;}
      </style>
    </div>`;
}

function createHost(html: string): HTMLElement {
  const host = document.createElement('div');
  host.className = 'ht-export-page';
  host.style.cssText =
    'position:fixed;left:-20000px;top:0;z-index:-1;pointer-events:none;background:#ffffff;';
  // class 选择器随样式一起注入，html2canvas 才能拿到边框与斑马纹。
  host.innerHTML = `<div class="ht-export-page">${html}</div>`;
  document.body.appendChild(host);
  return host;
}

function nextFrame(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => resolve()));
}

function base64FromDataUrl(dataUrl: string): string {
  const comma = dataUrl.indexOf(',');
  return comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl;
}

function pageTarget(target: string, format: ExportFormat, index: number, total: number): string {
  if (total <= 1) return target;
  const dot = target.lastIndexOf('.');
  const base = dot > 0 ? target.slice(0, dot) : target;
  const ext = dot > 0 ? target.slice(dot) : `.${format}`;
  return `${base}_${index + 1}${ext}`;
}

/** 前端渲染 PDF / PNG / JPG；CSV 由后端直接写文件。返回生成的文件页数。 */
export async function exportExamFile(
  payload: ExamExportPayload,
  format: ExportFormat,
  target: string,
): Promise<number> {
  if (format === 'csv') throw new Error('CSV 应由后端导出。');
  const [{ default: html2canvas }] = await Promise.all([import('html2canvas')]);
  // “做过的项目”现在一份报告一行，可容纳更多行；明细数据仍是多列宽表，维持原行数。
  const rowsPerPage = payload.content === 'items' ? 16 : PAGE_ROWS;
  const pages = payload.rows.length ? chunk(payload.rows, rowsPerPage) : [[]];
  const images: HTMLCanvasElement[] = [];

  for (const pageRows of pages) {
    const host = createHost(buildPageHtml(payload, pageRows));
    await nextFrame();
    try {
      const canvas = await html2canvas(host, {
        backgroundColor: '#ffffff',
        scale: 2,
        logging: false,
        windowWidth: Math.max(1600, host.scrollWidth),
        windowHeight: Math.max(1200, host.scrollHeight),
      });
      images.push(canvas);
    } finally {
      host.remove();
    }
  }

  if (format === 'pdf') {
    const { jsPDF } = await import('jspdf');
    const doc = new jsPDF({ orientation: 'landscape', unit: 'pt', format: 'a4' });
    const pageW = doc.internal.pageSize.getWidth();
    const pageH = doc.internal.pageSize.getHeight();
    const margin = 24;
    images.forEach((canvas, i) => {
      if (i > 0) doc.addPage();
      const imgW = pageW - margin * 2;
      const naturalH = (canvas.height * imgW) / canvas.width;
      const maxH = pageH - margin * 2;
      const scale = naturalH > maxH ? maxH / naturalH : 1;
      doc.addImage(
        canvas.toDataURL('image/jpeg', 0.92),
        'JPEG',
        margin,
        margin,
        imgW * scale,
        naturalH * scale,
      );
    });
    await writeExportFile(target, base64FromDataUrl(doc.output('dataurlstring')));
  } else {
    for (let i = 0; i < images.length; i += 1) {
      const dataUrl =
        format === 'png'
          ? images[i].toDataURL('image/png')
          : images[i].toDataURL('image/jpeg', 0.92);
      await writeExportFile(
        pageTarget(target, format, i, images.length),
        base64FromDataUrl(dataUrl),
      );
    }
  }
  return images.length;
}
