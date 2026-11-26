#!/usr/bin/env python3
"""Verify the two mandatory PDF routing scenarios."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PROJECT = ROOT.parent.parent
SIDECAR = ROOT / "extract_pdf.py"
FIXTURES = PROJECT / "tests" / "fixtures"

sys.path.insert(0, str(ROOT))


def parse(pdf: Path) -> dict:
    output = subprocess.check_output(
        [sys.executable, str(SIDECAR), str(pdf)], text=True, encoding="utf-8"
    )
    return json.loads(output)


def check_column_order() -> None:
    """双栏表格必须整列读完再读右表（不按行交叉）。"""
    import extract_pdf as ex

    def word(text: str, x0: float, x1: float, top: float = 100.0) -> dict:
        return {"text": text, "x0": x0, "x1": x1, "top": top, "bottom": top + 10}

    rows = [
        {"centre": 50.0, "words": [word("检验报告单", 20, 300, 45)]},
        {
            "centre": 100.0,
            "words": [
                word("代号", 25, 45),
                word("项目名称", 60, 110),
                word("结果", 160, 180),
                word("参考范围", 210, 250),
                word("代号", 315, 335),
                word("项目名称", 350, 400),
                word("结果", 450, 470),
                word("参考范围", 500, 540),
            ],
        },
        {
            "centre": 115.0,
            "words": [
                word("WBC", 25, 45),
                word("白细胞", 60, 90),
                word("5.21", 160, 185),
                word("3.5--9.5", 210, 250),
                word("10^9/L", 255, 290),
                word("MCV", 315, 340),
                word("平均红细胞体积", 350, 420),
                word("95.6", 450, 480),
                word("82--100", 500, 540),
            ],
        },
        {
            "centre": 130.0,
            "words": [
                word("HGB", 25, 45),
                word("血红蛋白", 60, 100),
                word("132.0", 160, 190),
                word("115--150", 210, 250),
                word("g/L", 255, 280),
            ],
        },
    ]
    lines = ex.column_order_lines(rows, 100.0, [25.0, 315.0])
    wbc = next(i for i, line in enumerate(lines) if line.startswith("WBC"))
    hgb = next(i for i, line in enumerate(lines) if line.startswith("HGB"))
    mcv = next(i for i, line in enumerate(lines) if line.startswith("MCV"))
    assert wbc < hgb < mcv, f"left table must finish before right table: {lines}"


def main() -> int:
    native = parse(FIXTURES / "native_text_no_items.pdf")
    assert native["hasTextLayer"] is True, "text-layer PDF must not be routed to OCR"
    assert "lab items" in native["pages"][0]["text"]

    scanned = parse(FIXTURES / "scanned_no_text.pdf")
    assert scanned["hasTextLayer"] is False, "scanned PDF must be routed to OCR"
    assert scanned["pages"][0]["text"].strip() == ""

    check_column_order()

    if len(sys.argv) > 1:
        real = parse(Path(sys.argv[1]))
        assert real["hasTextLayer"] is True
        text = real["pages"][0]["text"]
        for code in ("COL", "WBC(UF)", "KET"):
            assert code in text, f"missing {code} in real report"

    print("PASS: routing + column-order + (optional) real-report checks verified")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
