#!/usr/bin/env python3
"""Build the pdfplumber sidecar for the current Rust target triple."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PROJECT = ROOT.parent.parent


def main() -> int:
    target = subprocess.check_output(
        ["rustc", "--print", "host-tuple"], text=True
    ).strip()
    name = f"extract_pdf-{target}"
    dist = ROOT / "dist"
    build = ROOT / "build"
    dist.mkdir(parents=True, exist_ok=True)
    build.mkdir(parents=True, exist_ok=True)

    subprocess.check_call(
        [
            sys.executable,
            "-m",
            "PyInstaller",
            "--onefile",
            "--clean",
            "--noconfirm",
            "--name",
            name,
            "--exclude-module",
            "pandas",
            "--exclude-module",
            "numpy",
            "--exclude-module",
            "matplotlib",
            "--exclude-module",
            "scipy",
            "--exclude-module",
            "sqlalchemy",
            "--exclude-module",
            "pytest",
            "--exclude-module",
            "pydantic",
            "--distpath",
            str(dist),
            "--workpath",
            str(build),
            "--specpath",
            str(ROOT),
            str(ROOT / "extract_pdf.py"),
        ]
    )

    ext = ".exe" if os.name == "nt" else ""
    source = dist / f"{name}{ext}"
    target_dir = PROJECT / "src-tauri" / "binaries"
    target_dir.mkdir(parents=True, exist_ok=True)
    destination = target_dir / f"{name}{ext}"
    shutil.copy2(source, destination)
    print(destination)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
