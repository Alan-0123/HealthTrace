"""HealthTrace 图形化发布工具。

双击运行（建议用 pythonw / .pyw，避免弹出控制台黑窗口）。
只依赖 Python 标准库 + tkinter。
"""

from __future__ import annotations

import ctypes
import queue
import threading
import traceback
import webbrowser
from pathlib import Path

import tkinter as tk
from tkinter import filedialog, messagebox, scrolledtext, ttk

from release_core import (
    PublishConfig,
    Publisher,
    ReleaseError,
    build_preview,
    parse_version_from_package,
    validate_config,
)

APP_TITLE = "HealthTrace 发布工具"
DEFAULT_OWNER = "Alan-0123"
DEFAULT_REPO = "HealthTrace"
DEFAULT_KEY = "C:/Users/Micro/.tauri/healthtrace.key"
UI_FONT = ("Microsoft YaHei UI", 10)


def _enable_dpi_awareness() -> None:
    """声明 DPI 感知，避免 Windows 缩放后界面发虚。"""
    try:
        # Win10 1703+：Per-Monitor DPI Awareness v2
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
        return
    except Exception:
        pass
    try:
        # 老系统回退到系统级 DPI 感知
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


_enable_dpi_awareness()


class PublishApp(tk.Tk):
    def __init__(self) -> None:
        super().__init__()
        self.tk.call("tk", "scaling", self.winfo_fpixels("1i") / 72.0)
        self.option_add("*Font", UI_FONT)

        self.title(APP_TITLE)
        self.geometry("1120x860")
        self.minsize(1000, 720)

        self.q: queue.Queue[tuple[str, object]] = queue.Queue()
        self.running = False
        self.release_url = ""

        self.project_var = tk.StringVar()
        self.owner_var = tk.StringVar(value=DEFAULT_OWNER)
        self.repo_var = tk.StringVar(value=DEFAULT_REPO)
        self.current_var = tk.StringVar()
        self.new_var = tk.StringVar()
        self.feature_var = tk.StringVar()
        self.key_var = tk.StringVar(value=DEFAULT_KEY)
        self.token_var = tk.StringVar()

        self.test_var = tk.BooleanVar(value=True)
        self.autocommit_var = tk.BooleanVar(value=True)
        self.fallback_var = tk.BooleanVar(value=True)
        self.release_var = tk.BooleanVar(value=True)

        self._build_ui()
        self._load_defaults()
        self.after(100, self._poll_queue)

    # ------------------------------ UI ------------------------------

    def _build_ui(self) -> None:
        style = ttk.Style(self)
        style.configure(".", font=UI_FONT)
        style.configure("TLabelframe.Label", font=("Microsoft YaHei UI", 10, "bold"))

        main = ttk.Frame(self, padding=12)
        main.pack(fill="both", expand=True)

        basic = ttk.LabelFrame(main, text="项目与版本", padding=10)
        basic.pack(fill="x", pady=(0, 10))

        self._labeled_entry(basic, "项目路径：", self.project_var, 0, browse="dir")
        self._labeled_entry(basic, "GitHub 拥有者：", self.owner_var, 1)
        self._labeled_entry(basic, "GitHub 仓库：", self.repo_var, 1, column=2)
        self._labeled_entry(basic, "当前版本：", self.current_var, 2, readonly=True)
        self._labeled_entry(basic, "新版本：", self.new_var, 2, column=2)

        content = ttk.LabelFrame(main, text="发布内容", padding=10)
        content.pack(fill="x", pady=(0, 10))

        ttk.Label(content, text="发布说明：").grid(row=0, column=0, sticky="nw")
        self.notes_text = scrolledtext.ScrolledText(
            content, height=3, wrap="word", font=UI_FONT
        )
        self.notes_text.grid(row=0, column=1, columnspan=3, sticky="ew", padx=(6, 0))

        self._labeled_entry(content, "功能提交说明：", self.feature_var, 1, columnspan=3)

        options = ttk.LabelFrame(main, text="配置参数", padding=10)
        options.pack(fill="x", pady=(0, 10))

        self._labeled_entry(options, "签名私钥：", self.key_var, 0, browse="file")
        self._labeled_entry(options, "GitHub Token：", self.token_var, 1, show="*")
        ttk.Label(options, text="留空则读取本机 Git 凭据管理器。").grid(
            row=1, column=2, columnspan=2, sticky="w", padx=(8, 0)
        )

        checks = ttk.Frame(options)
        checks.grid(row=2, column=0, columnspan=4, sticky="w", pady=(8, 0))
        ttk.Checkbutton(checks, text="运行测试", variable=self.test_var).pack(side="left", padx=(0, 14))
        ttk.Checkbutton(checks, text="自动提交当前改动", variable=self.autocommit_var).pack(side="left", padx=(0, 14))
        ttk.Checkbutton(checks, text="push 失败时用 API 同步", variable=self.fallback_var).pack(side="left", padx=(0, 14))
        ttk.Checkbutton(checks, text="创建 Release 并上传", variable=self.release_var).pack(side="left")

        actions = ttk.Frame(main)
        actions.pack(fill="x", pady=(0, 10))
        self.preview_btn = ttk.Button(actions, text="预览发布信息", command=self._preview)
        self.preview_btn.pack(side="left", padx=(0, 8))
        self.run_btn = ttk.Button(actions, text="执行发布", command=self._start_publish)
        self.run_btn.pack(side="left", padx=(0, 8))
        self.clear_btn = ttk.Button(actions, text="清空日志", command=self._clear_log)
        self.clear_btn.pack(side="left", padx=(0, 8))
        self.open_btn = ttk.Button(actions, text="打开 Release", command=self._open_release, state="disabled")
        self.open_btn.pack(side="left")

        status_frame = ttk.Frame(main)
        status_frame.pack(fill="x", pady=(0, 8))
        self.status_var = tk.StringVar(value="就绪")
        ttk.Label(status_frame, textvariable=self.status_var).pack(side="left")
        self.progress = ttk.Progressbar(status_frame, mode="determinate", length=420)
        self.progress.pack(side="right")

        log_frame = ttk.LabelFrame(main, text="发布日志", padding=8)
        log_frame.pack(fill="both", expand=True)
        self.log_text = scrolledtext.ScrolledText(
            log_frame, wrap="word", height=18, font=UI_FONT
        )
        self.log_text.pack(fill="both", expand=True)
        self.log_text.tag_config("ok", foreground="#0a7f3f")
        self.log_text.tag_config("err", foreground="#c62828")
        self.log_text.tag_config("warn", foreground="#b26a00")
        self.log_text.tag_config("info", foreground="#333333")

        for child in main.winfo_children():
            child.columnconfigure(1, weight=1)

    def _labeled_entry(
        self,
        parent: ttk.Widget,
        label: str,
        variable: tk.StringVar,
        row: int,
        column: int = 0,
        columnspan: int = 1,
        browse: str | None = None,
        show: str | None = None,
        readonly: bool = False,
    ) -> None:
        ttk.Label(parent, text=label).grid(row=row, column=column, sticky="w")
        entry = ttk.Entry(
            parent,
            textvariable=variable,
            show=show,
            state="readonly" if readonly else "normal",
        )
        entry.grid(
            row=row,
            column=column + 1,
            columnspan=columnspan,
            sticky="ew",
            padx=(6, 0),
            pady=3,
        )
        if browse:
            def choose() -> None:
                if browse == "dir":
                    value = filedialog.askdirectory(initialdir=variable.get() or None)
                else:
                    value = filedialog.askopenfilename(initialdir=variable.get() or None)
                if value:
                    variable.set(value.replace("\\", "/"))

            ttk.Button(parent, text="浏览", command=choose).grid(
                row=row,
                column=column + 1 + columnspan,
                sticky="w",
                padx=(6, 0),
            )

    def _load_defaults(self) -> None:
        project = Path(__file__).resolve().parents[2]
        self.project_var.set(str(project).replace("\\", "/"))
        try:
            self.current_var.set(parse_version_from_package(project))
        except Exception:
            self.current_var.set("")
        self._append_log(f"已载入默认项目路径：{project}")

    # ------------------------------ 交互 ------------------------------

    def _collect_config(self) -> PublishConfig:
        root = Path(self.project_var.get().strip()).expanduser()
        notes = self.notes_text.get("1.0", "end").strip()
        return PublishConfig(
            project_root=str(root),
            owner=self.owner_var.get().strip(),
            repo=self.repo_var.get().strip(),
            current_version=self.current_var.get().strip(),
            new_version=self.new_var.get().strip(),
            release_notes=notes,
            feature_commit_message=self.feature_var.get().strip(),
            signing_key=self.key_var.get().strip(),
            github_token=self.token_var.get().strip(),
            run_tests=self.test_var.get(),
            auto_commit_changes=self.autocommit_var.get(),
            sync_with_api_fallback=self.fallback_var.get(),
            create_release=self.release_var.get(),
        )

    def _preview(self) -> None:
        try:
            cfg = self._collect_config()
            validate_config(cfg, lambda _msg: None)
            preview = build_preview(cfg)
            self._append_log(preview, "info")
        except Exception as exc:
            messagebox.showerror("预览失败", str(exc))

    def _start_publish(self) -> None:
        if self.running:
            return
        cfg = self._collect_config()
        try:
            validate_config(cfg, lambda _msg: None)
        except Exception as exc:
            messagebox.showerror("参数校验失败", str(exc))
            return

        answer = messagebox.askyesno(
            "确认发布",
            f"即将从 v{cfg.current_version or '当前版本'} 发布到 v{cfg.new_version}。\n"
            "会执行提交、构建、推送和 Release 上传。确认继续？",
        )
        if not answer:
            return

        self.running = True
        self.release_url = ""
        self.open_btn.config(state="disabled")
        self.run_btn.config(state="disabled")
        self.preview_btn.config(state="disabled")
        self.progress["value"] = 0
        self.status_var.set("正在发布…")

        thread = threading.Thread(target=self._worker, args=(cfg,), daemon=True)
        thread.start()

    def _worker(self, cfg: PublishConfig) -> None:
        def log(msg: str) -> None:
            self.q.put(("log", msg))

        def progress(current: int, total: int, name: str) -> None:
            self.q.put(("progress", (current, total, name)))

        try:
            publisher = Publisher(cfg, log, progress)
            publisher.run()
            self.q.put(("done", ""))
        except Exception as exc:  # noqa: BLE001
            self.q.put(("error", traceback.format_exc() if not isinstance(exc, ReleaseError) else str(exc)))

    def _poll_queue(self) -> None:
        while True:
            try:
                kind, payload = self.q.get_nowait()
            except queue.Empty:
                break

            if kind == "log":
                self._append_log(str(payload))
                text = str(payload)
                if "Release 已创建：" in text:
                    self.release_url = text.split("Release 已创建：", 1)[1].strip()
            elif kind == "progress":
                current, total, name = payload  # type: ignore[misc]
                self.progress["maximum"] = total
                self.progress["value"] = current
                self.status_var.set(f"[{current}/{total}] {name}")
            elif kind == "done":
                self.status_var.set("发布成功")
                self._append_log("发布成功。", "ok")
                self._finish()
            elif kind == "error":
                self.status_var.set("发布失败")
                self._append_log("发布失败：", "err")
                self._append_log(str(payload), "err")
                self._finish()
                messagebox.showerror("发布失败", str(payload))

        self.after(100, self._poll_queue)

    def _finish(self) -> None:
        self.running = False
        self.run_btn.config(state="normal")
        self.preview_btn.config(state="normal")
        if self.release_url:
            self.open_btn.config(state="normal")

    def _append_log(self, text: str, tag: str | None = None) -> None:
        if tag is None:
            if "失败" in text or "错误" in text or "Exception" in text:
                tag = "err"
            elif "成功" in text or "完成" in text or "已上传" in text or text.startswith("完成："):
                tag = "ok"
            elif "警告" in text or "跳过" in text or "改用" in text:
                tag = "warn"
            else:
                tag = "info"
        self.log_text.insert("end", text + "\n", tag)
        self.log_text.see("end")

    def _clear_log(self) -> None:
        self.log_text.delete("1.0", "end")

    def _open_release(self) -> None:
        if self.release_url:
            webbrowser.open(self.release_url)


def main() -> None:
    app = PublishApp()
    app.mainloop()


if __name__ == "__main__":
    main()
