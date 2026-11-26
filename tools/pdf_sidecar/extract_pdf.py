#!/usr/bin/env python3
"""HealthTrace PDF sidecar.

Uses pdfplumber only. Native text PDFs return reconstructed text lines;
scanned PDFs return hasTextLayer=false and no text. This script never calls OCR.

Column-aware reading order
--------------------------
Lab reports commonly place two item tables side by side on one page. Reading
them strictly line by line interleaves the two tables, which breaks the natural
reading order (finish the left table, then the right one) and can mis-associate
values when the blocks do not share row heights.

This module therefore detects the table header row (代号 / 项目名称 / 结果 /
参考范围 ...). Each occurrence of the leading label (代号 / 项目名称) marks the
start of a table block, i.e. the exact column boundary. Rows are then emitted
block by block: the whole left table first, then the right table. Rows that
span several blocks (page header, signatures, footnotes) are emitted once, in
place, in top-to-bottom order.

Pages without a recognisable table header fall back to the previous behaviour
(split each visual row at a fixed ratio) so nothing regresses.
"""

from __future__ import annotations

import json
import re
import sys
from typing import Any, Dict, List, Optional, Sequence, Tuple

import pdfplumber

# 兜底：无表头时按页宽比例切分左右两栏（保留原有行为）。
SPLIT_RATIO = 0.45
Y_TOLERANCE = 4.5
X_TOLERANCE = 1.2
WORD_Y_TOLERANCE = 2.0
# 两表之间允许拆分的最小列缝宽度（pt）；小于该值说明是同一段连续文字。
MIN_COLUMN_GAP = 12.0
# 列分界相对“下一张表起始列”的左移量：左表内容绝不会越过该列缝。
BOUNDARY_OFFSET = 2.0

# 表头标签：出现 >= 2 个视为表格表头行。
HEADER_LABELS = {
    "代号",
    "项目名称",
    "项目",
    "检验项目",
    "检测项目",
    "检查项目",
    "结果",
    "结",
    "果",
    "检测结果",
    "检验结果",
    "测定值",
    "参考范围",
    "参考值",
    "参考区间",
    "正常参考值",
    "单位",
    "提示",
}
# 表格起始列标签：每个出现位置代表一张新表（列边界）。
HEADER_START_CODE = {"代号"}
HEADER_START_NAME = {"项目名称", "项目", "检验项目", "检测项目", "检查项目"}


def normalize_word(text: str) -> str:
    text = text.replace("\u00a0", " ")
    # pdfplumber sometimes places the integer part before a full-width close paren:
    # "视野1）.22" -> "视野） 1.22"
    text = re.sub(r"(\d+)）\.(\d+)", r"） \1.\2", text)
    return text.strip()


def _label(text: str) -> str:
    return text.replace(" ", "").replace("\u00a0", "").strip()


def group_rows(words: Sequence[Dict[str, Any]], tolerance: float = Y_TOLERANCE) -> List[Dict[str, Any]]:
    """Cluster words into visual rows by vertical centre.

    The running average keeps long tables from drifting apart when line heights
    are not perfectly uniform.
    """
    rows: List[Dict[str, Any]] = []
    for word in sorted(words, key=lambda w: (w["top"] + w["bottom"]) / 2):
        centre = (word["top"] + word["bottom"]) / 2
        if rows and abs(centre - rows[-1]["centre"]) <= tolerance:
            rows[-1]["words"].append(word)
            count = len(rows[-1]["words"])
            rows[-1]["centre"] = (
                rows[-1]["centre"] * (count - 1) + centre
            ) / count
        else:
            rows.append({"centre": centre, "words": [word]})
    for row in rows:
        row["words"].sort(key=lambda w: float(w["x0"]))
    return rows


def row_text(words: Sequence[Dict[str, Any]]) -> str:
    parts = [normalize_word(w["text"]) for w in words]
    parts = [p for p in parts if p]
    return re.sub(r"\s+", " ", " ".join(parts)).strip()


def _unique(sorted_values: Sequence[float], min_gap: float = 12.0) -> List[float]:
    out: List[float] = []
    for value in sorted(sorted_values):
        if not out or value - out[-1] > min_gap:
            out.append(value)
    return out


def detect_table_starts(rows: Sequence[Dict[str, Any]]) -> Optional[Tuple[float, List[float]]]:
    """Find the table header row and its column-block start positions.

    Returns (header_centre, starts) or None. `starts` has one entry per table
    block; the boundary between block i and i+1 is `starts[i + 1]`.
    """
    best: Optional[Tuple[float, List[float]]] = None
    for row in rows:
        words = row["words"]
        labels = [_label(w["text"]) for w in words]
        hits = sum(1 for text in labels if text in HEADER_LABELS)
        if hits < 2:
            continue
        starts = [
            float(w["x0"])
            for w, text in zip(words, labels)
            if text in HEADER_START_CODE
        ]
        if not starts:
            starts = [
                float(w["x0"])
                for w, text in zip(words, labels)
                if text in HEADER_START_NAME
            ]
        starts = _unique(starts)
        if not starts:
            continue
        if best is None or len(starts) > len(best[1]):
            best = (float(row["centre"]), starts)
    return best


def _block_of(word: Dict[str, Any], boundaries: Sequence[float]) -> int:
    """按词中心落在哪一栏归属表格：boundaries[i] 是第 i 张表与第 i+1 张表的分界。"""
    centre = (float(word["x0"]) + float(word["x1"])) / 2
    index = 0
    for i, boundary in enumerate(boundaries):
        if centre >= boundary:
            index = i + 1
    return index


def column_order_lines(
    rows: Sequence[Dict[str, Any]],
    header_centre: float,
    starts: Sequence[float],
) -> List[str]:
    """Emit one table block at a time (left table fully, then the next).

    同一视觉行若属于不同表格：列缝足够宽（>= MIN_COLUMN_GAP）则按表拆成多行；
    列缝过窄说明是同一段连续文字（页眉、脚注），整行原样输出。
    行距明显变大（段落/表格结束）时先冲刷缓冲区，避免页脚混进表格末尾。
    """
    buffers: List[List[str]] = [[] for _ in starts]
    # 分界取“下一张表的起始列”略向左：左表内容永远不会越过那条列缝。
    boundaries = [float(start) - BOUNDARY_OFFSET for start in starts[1:]]

    def flush(out: List[str]) -> None:
        for buffer in buffers:
            out.extend(buffer)
            buffer.clear()

    body = [row for row in rows if float(row["centre"]) >= header_centre]
    gaps = [
        float(body[i]["centre"]) - float(body[i - 1]["centre"]) for i in range(1, len(body))
    ]
    positive = sorted(gap for gap in gaps if gap > 0)
    median_gap = positive[len(positive) // 2] if positive else 0.0
    heights = sorted(float(w["bottom"]) - float(w["top"]) for row in body for w in row["words"])
    median_height = heights[len(heights) // 2] if heights else 0.0
    # 段落/表格结束的分段阈值：明显大于本页正常行距时才认为是“出表”。
    section_gap = max(median_gap * 1.7, median_height * 1.9, 14.0)

    lines: List[str] = []
    previous_centre: Optional[float] = None
    seen_table_rows = False

    for row in rows:
        words = row["words"]
        centre = float(row["centre"])
        if centre < header_centre:
            # 表头之上（页眉、患者信息）：保持原始位置与整行文本。
            flush(lines)
            text = row_text(words)
            if text:
                lines.append(text)
            continue

        if seen_table_rows and previous_centre is not None and centre - previous_centre >= section_gap:
            flush(lines)
        previous_centre = centre

        # 按“所属表格”切段：块编号变化且留白够宽，才是真正的列边界。
        segments: List[List[Dict[str, Any]]] = [[]]
        previous_block = _block_of(words[0], boundaries)
        for word in words:
            block = _block_of(word, boundaries)
            if segments[-1]:
                gap = float(word["x0"]) - float(segments[-1][-1]["x1"])
                if block != previous_block and gap >= MIN_COLUMN_GAP:
                    segments.append([])
                elif block != previous_block and gap < MIN_COLUMN_GAP:
                    # 连续文字跨过两栏（页脚/标题），整行不拆。
                    block = previous_block
            segments[-1].append(word)
            previous_block = block

        if not words:
            continue
        seen_table_rows = True
        for segment in segments:
            if not segment:
                continue
            index = _block_of(segment[0], boundaries)
            text = row_text(segment)
            if text:
                buffers[index].append(text)

    flush(lines)
    return lines


def fallback_lines(rows: Sequence[Dict[str, Any]], page_width: float) -> List[str]:
    """Legacy behaviour: split every visual row into two halves."""
    split_x = page_width * SPLIT_RATIO
    lines: List[str] = []
    for row in rows:
        for group in (
            [w for w in row["words"] if float(w["x0"]) < split_x],
            [w for w in row["words"] if float(w["x0"]) >= split_x],
        ):
            if not group:
                continue
            text = row_text(sorted(group, key=lambda w: float(w["x0"])))
            if text:
                lines.append(text)
    return lines


def page_lines(page: Any) -> List[str]:
    words = page.extract_words(
        x_tolerance=X_TOLERANCE,
        y_tolerance=WORD_Y_TOLERANCE,
        keep_blank_chars=False,
    )
    if not words:
        return []

    rows = group_rows(words)
    detected = detect_table_starts(rows)
    if detected is None:
        return fallback_lines(rows, float(page.width))

    header_centre, starts = detected
    if len(starts) < 2:
        # 单表格页面：逐行输出即可，不做无依据的左右切分。
        lines = [row_text(row["words"]) for row in rows]
        return [line for line in lines if line]
    return column_order_lines(rows, header_centre, starts)


def extract(path: str) -> Dict[str, Any]:
    pages: List[Dict[str, Any]] = []
    with pdfplumber.open(path) as pdf:
        for index, page in enumerate(pdf.pages, 1):
            meaningful_chars = sum(
                1 for ch in page.chars if not str(ch.get("text", "")).isspace()
            )
            page_text = "\n".join(page_lines(page)) if meaningful_chars else ""
            pages.append(
                {
                    "pageNo": index,
                    "text": page_text,
                    "meaningfulChars": meaningful_chars,
                }
            )
    return {
        "engine": "pdfplumber",
        "hasTextLayer": any(p["meaningfulChars"] > 0 for p in pages),
        "pageCount": len(pages),
        "pages": pages,
    }


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: extract_pdf.py <pdf-path>", file=sys.stderr)
        return 2
    try:
        result = extract(sys.argv[1])
    except Exception as exc:  # noqa: BLE001 - sidecar must report any failure
        print(str(exc), file=sys.stderr)
        return 1
    payload = json.dumps(result, ensure_ascii=False).encode("utf-8")
    sys.stdout.buffer.write(payload)
    sys.stdout.buffer.flush()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
