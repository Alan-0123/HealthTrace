"""HealthTrace 发布流程核心逻辑。

只依赖 Python 标准库。图形界面在 publish_gui.pyw 中，本文件负责：

1. 输入校验；
2. git / pnpm / cargo / tauri 命令调用；
3. 版本号升级与发布说明更新；
4. GitHub Release 创建与资产上传；
5. git push 失败时的 GitHub API 提交同步备用方案。

设计原则：不写死 token，不做 force push，不覆盖已有 Release。
"""

from __future__ import annotations

import base64
import json
import os
import re
import shutil
import subprocess
import sys
import urllib.error
import urllib.request
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Callable, Iterable

VERSION_RE = re.compile(r"^\d+\.\d+\.\d+$")
# pnpm / vite 在终端输出颜色与样式控制码；写入 GUI 日志前必须移除，
# 否则会显示成 "[2mdist/..." 这类看似乱码的字符。
ANSI_ESCAPE_RE = re.compile(
    r"\x1B\[[0-?]*[ -/]*[@-~]|\x1B\][^\x07]*(?:\x07|\x1B\\)"
)

VERSION_FILES = (
    "package.json",
    "src-tauri/Cargo.toml",
    "src-tauri/Cargo.lock",
    "src-tauri/tauri.conf.json",
)

UPDATE_GUIDE = "docs/UPDATE_GUIDE.md"
DIST_ASSETS = "dist/assets"

LogFn = Callable[[str], None]
ProgressFn = Callable[[int, int, str], None]

NO_PROXY_ENV = {"NO_PROXY": "*", "no_proxy": "*"}


class ReleaseError(Exception):
    """发布流程中的可预期错误，界面会直接显示给用户。"""


@dataclass
class PublishConfig:
    project_root: str
    owner: str
    repo: str
    current_version: str
    new_version: str
    release_notes: str
    feature_commit_message: str
    signing_key: str
    github_token: str = ""
    run_tests: bool = True
    auto_commit_changes: bool = True
    sync_with_api_fallback: bool = True
    create_release: bool = True


def _creationflags() -> int:
    """Windows 下禁止子进程弹出黑色控制台窗口。"""
    if sys.platform == "win32":
        return getattr(subprocess, "CREATE_NO_WINDOW", 0)
    return 0


def _env(extra: dict[str, str] | None = None) -> dict[str, str]:
    env = os.environ.copy()
    env.update(NO_PROXY_ENV)
    if extra:
        env.update(extra)
    return env


def _resolve_executable(program: str) -> str:
    """Windows 下把 PATH 中的 .CMD / .BAT 启动器解析为绝对路径。"""
    found = shutil.which(program)
    if not found:
        raise ReleaseError(f"找不到可执行文件：{program}。请检查 PATH 或安装对应工具。")
    return found


def run_command(
    cmd: list[str],
    cwd: Path,
    log: LogFn,
    extra_env: dict[str, str] | None = None,
    check: bool = True,
) -> int:
    """执行命令并把输出实时写入日志。"""
    argv = list(cmd)
    argv[0] = _resolve_executable(argv[0])
    log("> " + " ".join(argv))
    proc = subprocess.Popen(
        argv,
        cwd=str(cwd),
        env=_env(extra_env),
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
        creationflags=_creationflags(),
    )
    assert proc.stdout is not None
    for line in proc.stdout:
        log(ANSI_ESCAPE_RE.sub("", line).rstrip("\r\n"))
    code = proc.wait()
    if check and code != 0:
        raise ReleaseError(f"命令执行失败（退出码 {code}）：{' '.join(cmd)}")
    return code


def git_output(root: Path, args: list[str]) -> str:
    """执行只读 git 命令并返回 stdout。

    统一关闭 core.quotePath，避免中文文件名在 --name-only 输出中变成
    "\\345\\220..." 八进制转义，导致 API 同步时找不到本地文件。
    """
    proc = subprocess.run(
        ["git", "-C", str(root), "-c", "core.quotePath=false", *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
        creationflags=_creationflags(),
    )
    if proc.returncode != 0:
        raise ReleaseError(f"git {args[0]} 失败：{proc.stderr.strip()}")
    return proc.stdout.strip()


def git_head(root: Path) -> str:
    return git_output(root, ["rev-parse", "HEAD"])


def has_changes(root: Path) -> bool:
    return bool(git_output(root, ["status", "--porcelain"]))


def changed_paths(root: Path, commit_sha: str) -> list[str]:
    out = git_output(
        root,
        ["diff-tree", "--no-commit-id", "--name-only", "-r", commit_sha],
    )
    return [line.strip() for line in out.splitlines() if line.strip()]


def read_text(path: Path) -> str:
    with open(path, "r", encoding="utf-8", newline="") as fh:
        return fh.read()


def write_text(path: Path, text: str) -> None:
    with open(path, "w", encoding="utf-8", newline="") as fh:
        fh.write(text)


def parse_version_from_package(root: Path) -> str:
    data = json.loads(read_text(root / "package.json"))
    version = data.get("version")
    if not isinstance(version, str) or not VERSION_RE.match(version):
        raise ReleaseError("package.json 中没有合法版本号。")
    return version


def parse_version_from_tauri(root: Path) -> str:
    data = json.loads(read_text(root / "src-tauri" / "tauri.conf.json"))
    version = data.get("version")
    if not isinstance(version, str) or not VERSION_RE.match(version):
        raise ReleaseError("tauri.conf.json 中没有合法版本号。")
    return version


def version_tuple(version: str) -> tuple[int, int, int]:
    return tuple(int(part) for part in version.split("."))  # type: ignore[return-value]


def get_github_token(root: Path, explicit: str) -> str:
    """优先使用输入框 token；为空则读取 git credential helper。"""
    if explicit.strip():
        return explicit.strip()

    proc = subprocess.run(
        ["git", "-C", str(root), "credential", "fill"],
        input="protocol=https\nhost=github.com\n\n",
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
        creationflags=_creationflags(),
    )
    for line in proc.stdout.splitlines():
        if line.startswith("password="):
            return line[len("password=") :].strip()
    raise ReleaseError(
        "没有取得 GitHub token。请填写 Personal Access Token，"
        "或先在本机配置并登录 Git 凭据管理器。"
    )


def validate_config(cfg: PublishConfig, log: LogFn) -> Path:
    root = Path(cfg.project_root).expanduser()
    if not root.exists() or not root.is_dir():
        raise ReleaseError("项目路径不存在。")
    if not (root / ".git").exists():
        raise ReleaseError("项目路径不是 Git 仓库。")

    required = (*VERSION_FILES, UPDATE_GUIDE)
    for rel in required:
        if not (root / rel).exists():
            raise ReleaseError(f"缺少必要文件：{rel}")

    if not VERSION_RE.match(cfg.new_version):
        raise ReleaseError("新版本格式应为 x.y.z，例如 1.0.9。")

    current = parse_version_from_package(root)
    tauri_version = parse_version_from_tauri(root)
    if current != tauri_version:
        raise ReleaseError(
            f"版本号不一致：package.json={current}，tauri.conf.json={tauri_version}"
        )
    if cfg.current_version and cfg.current_version != current:
        log(f"提示：界面旧版本 {cfg.current_version} 与项目 {current} 不同，以项目实际版本为准。")
    if version_tuple(cfg.new_version) <= version_tuple(current):
        raise ReleaseError("新版本必须大于当前版本。")

    if not cfg.release_notes.strip():
        raise ReleaseError("发布说明不能为空。")
    if not cfg.owner.strip() or not cfg.repo.strip():
        raise ReleaseError("GitHub owner / repo 不能为空。")
    if cfg.create_release or cfg.sync_with_api_fallback:
        get_github_token(root, cfg.github_token)  # 仅校验，不打印
    # 构建一定会用到签名私钥，因此无论是否跳过测试都要校验。
    key = Path(cfg.signing_key).expanduser()
    if not key.exists():
        raise ReleaseError(f"签名私钥不存在：{key}")
    return root


def build_preview(cfg: PublishConfig) -> str:
    root = Path(cfg.project_root).expanduser()
    current = parse_version_from_package(root)
    bundle = root / "src-tauri" / "target" / "release" / "bundle" / "nsis"
    lines = [
        "发布预览",
        "=" * 40,
        f"项目路径：{root}",
        f"GitHub：{cfg.owner}/{cfg.repo}",
        f"当前版本：{current}",
        f"新版本：{cfg.new_version}",
        f"Tag：v{cfg.new_version}",
        f"发布说明：{cfg.release_notes.strip()}",
        f"功能提交说明：{cfg.feature_commit_message.strip() or '（当前改动将随版本提交一起提交）'}",
        f"签名私钥：{cfg.signing_key}",
        f"构建输出：{bundle}",
        "将上传资产：",
        f"  - HealthTrace_{cfg.new_version}_x64-setup.exe",
        f"  - HealthTrace_{cfg.new_version}_x64-setup.exe.sig",
        "  - latest.json",
        f"运行测试：{'是' if cfg.run_tests else '否'}",
        f"创建 Release：{'是' if cfg.create_release else '否'}",
    ]
    return "\n".join(lines)


def bump_versions(root: Path, old: str, new: str, notes: str) -> None:
    """升级四处版本号，并更新 UPDATE_GUIDE.md。"""
    package = root / "package.json"
    text = read_text(package)
    text = text.replace(f'"version": "{old}"', f'"version": "{new}"', 1)
    write_text(package, text)

    cargo = root / "src-tauri" / "Cargo.toml"
    text = read_text(cargo)
    text = re.sub(rf'^version = "{re.escape(old)}"', f'version = "{new}"', text, count=1, flags=re.M)
    write_text(cargo, text)

    lock = root / "src-tauri" / "Cargo.lock"
    text = read_text(lock)
    text = re.sub(
        rf'(name = "health-trace"\nversion = "){re.escape(old)}(")',
        rf"\g<1>{new}\g<2>",
        text,
        count=1,
    )
    write_text(lock, text)

    tauri_conf = root / "src-tauri" / "tauri.conf.json"
    text = read_text(tauri_conf)
    text = text.replace(f'"version": "{old}"', f'"version": "{new}"', 1)
    write_text(tauri_conf, text)

    guide = root / UPDATE_GUIDE
    lines = read_text(guide).splitlines()
    updated: list[str] = []
    for line in lines:
        if line.startswith("补充说明：从"):
            updated.append(line)
        else:
            updated.append(line.replace(old, new))
    note = f"补充说明：从 `{new}` 起，{notes.strip()}。"
    if note not in updated:
        updated.extend(["", note])
    write_text(guide, "\n".join(updated).rstrip() + "\n")


def backup_dist_assets(root: Path, log: LogFn) -> None:
    assets = root / DIST_ASSETS
    if not assets.exists():
        assets.mkdir(parents=True, exist_ok=True)
        log("dist/assets 不存在，已创建空目录。")
        return
    stamp = datetime.now().strftime("%Y%m%d-%H%M")
    backup = root / ".workbuddy" / "old-dist-assets" / f"assets-{stamp}"
    if backup.exists():
        log(f"备份目录已存在，跳过：{backup}")
        return
    backup.parent.mkdir(parents=True, exist_ok=True)
    assets.rename(backup)
    assets.mkdir(parents=True, exist_ok=True)
    log(f"已备份旧构建产物：{backup}")


class GitHubClient:
    """最小 GitHub REST API 客户端，不依赖第三方库。"""

    def __init__(self, token: str, owner: str, repo: str):
        self.token = token
        self.base = f"/repos/{owner}/{repo}"
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def _request(
        self,
        method: str,
        path: str,
        body: object | None = None,
        upload: bool = False,
        raw: bytes | None = None,
    ) -> dict:
        host = "https://uploads.github.com" if upload else "https://api.github.com"
        data = raw if raw is not None else (json.dumps(body).encode("utf-8") if body is not None else None)
        headers = {
            "Authorization": f"Bearer {self.token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
        }
        if data is not None:
            headers["Content-Type"] = "application/octet-stream" if upload else "application/json"
        req = urllib.request.Request(host + path, data=data, headers=headers, method=method)
        try:
            with self.opener.open(req, timeout=120) as resp:
                content = resp.read()
        except urllib.error.HTTPError as exc:
            detail = exc.read().decode("utf-8", errors="replace")
            raise ReleaseError(f"GitHub API 失败：HTTP {exc.code}\n{detail}") from exc
        except Exception as exc:  # noqa: BLE001
            raise ReleaseError(f"GitHub API 请求失败：{exc}") from exc
        return json.loads(content) if content else {}

    def get_ref(self, branch: str = "main") -> dict:
        return self._request("GET", f"{self.base}/git/ref/heads/{branch}")

    def get_commit(self, sha: str) -> dict:
        return self._request("GET", f"{self.base}/git/commits/{sha}")

    def create_blob(self, text: str) -> str:
        return self._request("POST", f"{self.base}/git/blobs", {"content": text, "encoding": "utf-8"})["sha"]

    def create_tree(self, base_tree: str, entries: list[dict]) -> str:
        return self._request("POST", f"{self.base}/git/trees", {"base_tree": base_tree, "tree": entries})["sha"]

    def create_commit(self, message: str, tree: str, parents: list[str], date: str) -> str:
        who = {
            "name": "Alan-0123",
            "email": "Alan-0123@users.noreply.github.com",
            "date": date,
        }
        return self._request(
            "POST",
            f"{self.base}/git/commits",
            {"message": message, "tree": tree, "parents": parents, "author": who, "committer": who},
        )["sha"]

    def update_ref(self, sha: str, branch: str = "main") -> None:
        self._request("PATCH", f"{self.base}/git/refs/heads/{branch}", {"sha": sha, "force": False})

    def get_file_text(self, path: str, ref: str = "main") -> str:
        data = self._request("GET", f"{self.base}/contents/{path}?ref={ref}")
        return base64.b64decode(data["content"]).decode("utf-8")

    def get_release_by_tag(self, tag: str) -> dict:
        return self._request("GET", f"{self.base}/releases/tags/{tag}")

    def create_release(self, tag: str, version: str, notes: str) -> dict:
        return self._request(
            "POST",
            f"{self.base}/releases",
            {
                "tag_name": tag,
                "target_commitish": "main",
                "name": f"HealthTrace {version}",
                "body": notes,
                "draft": False,
                "prerelease": False,
            },
        )

    def upload_asset(self, release_id: int, name: str, content: bytes) -> None:
        self._request("POST", f"{self.base}/releases/{release_id}/assets?name={name}", upload=True, raw=content)


def commit_meta(root: Path, sha: str) -> tuple[str, str]:
    raw = git_output(root, ["show", "-s", "--format=%B%x1f%at", sha])
    message, timestamp = raw.split("\x1f", 1)
    dt = datetime.fromtimestamp(int(timestamp.strip()), tz=timezone.utc).astimezone()
    return message.strip(), dt.isoformat(timespec="seconds")


def find_sync_base_commit(root: Path, client: GitHubClient, log: LogFn) -> str:
    """找到与远端 main 内容对应的本地提交，作为 API 同步起点。

    远端提交 SHA 与本地不同时，不能直接用 merge-base。用远端 package.json 的版本号
    反查本地的版本提交，可避免漏掉上一次失败运行遗留的本地提交。
    """
    try:
        remote_version = json.loads(client.get_file_text("package.json")).get("version")
    except Exception as exc:  # noqa: BLE001
        log(f"无法读取远端版本号，回退到仅同步本次提交：{exc}")
        return ""
    if not remote_version:
        return ""
    subject = f"chore(release): 升级版本到 v{remote_version}"
    for line in git_output(root, ["log", "--format=%H%x1f%s"]).splitlines():
        if "\x1f" not in line:
            continue
        sha, message = line.split("\x1f", 1)
        if message.strip() == subject:
            log(f"API 同步基点：{sha[:7]}（远端版本 {remote_version}）")
            return sha
    log(f"未找到远端版本 {remote_version} 对应的本地提交，回退到仅同步本次提交。")
    return ""


def sync_commits_via_api(
    root: Path,
    client: GitHubClient,
    commits: Iterable[tuple[str, list[str]]],
    log: LogFn,
) -> None:
    """当 git push 因历史分叉被拒绝时，用 API 在本地内容基础上重建提交。"""
    remote = client.get_ref("main")["object"]["sha"]
    base_tree = client.get_commit(remote)["tree"]["sha"]
    parent = remote

    for sha, paths in commits:
        message, date = commit_meta(root, sha)
        entries = []
        for path in paths:
            full = root / path
            if not full.exists():
                raise ReleaseError(f"提交 {sha[:7]} 涉及的文件不存在：{path}")
            entries.append({"path": path, "mode": "100644", "type": "blob", "sha": client.create_blob(read_text(full))})
        tree = client.create_tree(base_tree, entries)
        parent = client.create_commit(message, tree, [parent], date)
        base_tree = tree
        log(f"已通过 API 重建提交 {sha[:7]} → {parent[:7]}")

    client.update_ref(parent)
    log(f"远端 main 已更新到 {parent[:7]}")


class Publisher:
    """按顺序执行完整发布流程。"""

    def __init__(self, cfg: PublishConfig, log: LogFn, progress: ProgressFn):
        self.cfg = cfg
        self.log = log
        self.progress = progress
        self.root = Path(cfg.project_root).expanduser()
        self.token = ""
        self.client: GitHubClient | None = None

    def run(self) -> None:
        cfg = self.cfg
        self.root = validate_config(cfg, self.log)
        self.token = get_github_token(self.root, cfg.github_token)
        if cfg.create_release or cfg.sync_with_api_fallback:
            self.client = GitHubClient(self.token, cfg.owner, cfg.repo)

        old = parse_version_from_package(self.root)
        new = cfg.new_version
        tag = f"v{new}"
        total = 13
        step = 0

        def advance(name: str) -> None:
            nonlocal step
            step += 1
            self.progress(step, total, name)
            self.log(f"完成：{name}")

        self.log(f"开始发布：{old} → {new}")
        advance("校验参数")

        rollback_tag = f"{tag}-pre-release-{datetime.now().strftime('%Y%m%d-%H%M')}"
        git_output(self.root, ["tag", rollback_tag])
        self.log(f"回滚 tag：{rollback_tag}")
        advance("创建回滚 tag")

        feature_sha = ""
        if has_changes(self.root):
            if not cfg.auto_commit_changes:
                raise ReleaseError("存在未提交改动，但已关闭自动提交。请先手动提交或勾选自动提交。")
            if not cfg.feature_commit_message.strip():
                raise ReleaseError("存在未提交改动，请填写功能提交说明。")
            run_command(["git", "-C", str(self.root), "add", "-A"], self.root, self.log)
            run_command(
                ["git", "-C", str(self.root), "commit", "-m", cfg.feature_commit_message.strip()],
                self.root,
                self.log,
            )
            feature_sha = git_head(self.root)
            self.log(f"功能提交：{feature_sha[:7]}")
        else:
            self.log("没有未提交改动，跳过功能提交。")
            feature_sha = git_head(self.root)
        advance("提交功能改动")

        if cfg.run_tests:
            run_command(["pnpm", "--dir", str(self.root), "typecheck"], self.root, self.log)
            run_command(
                [
                    "cargo",
                    "test",
                    "--manifest-path",
                    str(self.root / "src-tauri" / "Cargo.toml"),
                    "--lib",
                ],
                self.root,
                self.log,
            )
        else:
            self.log("已跳过测试。")
        advance("运行测试")

        bump_versions(self.root, old, new, cfg.release_notes)
        self.log("版本号与发布说明已更新。")
        advance("升级版本号")

        run_command(
            ["git", "-C", str(self.root), "add", "-A"],
            self.root,
            self.log,
        )
        run_command(
            ["git", "-C", str(self.root), "commit", "-m", f"chore(release): 升级版本到 {tag}"],
            self.root,
            self.log,
        )
        version_sha = git_head(self.root)
        self.log(f"版本提交：{version_sha[:7]}")
        advance("提交版本升级")

        backup_dist_assets(self.root, self.log)
        advance("备份旧构建产物")

        run_command(
            [
                "pnpm",
                "--dir",
                str(self.root),
                "tauri",
                "build",
            ],
            self.root,
            self.log,
            extra_env={"TAURI_SIGNING_PRIVATE_KEY": cfg.signing_key},
        )
        advance("构建签名安装包")

        run_command(
            ["pnpm", "--dir", str(self.root), "release:latest"],
            self.root,
            self.log,
            extra_env={"RELEASE_NOTES": cfg.release_notes.strip()},
        )
        advance("生成 latest.json")

        push_code = run_command(
            ["git", "-C", str(self.root), "push", "origin", "main"],
            self.root,
            self.log,
            check=False,
        )
        if push_code != 0:
            if not cfg.sync_with_api_fallback or self.client is None:
                raise ReleaseError("git push 失败，且未启用 API 备用同步。")
            self.log("git push 失败，改用 GitHub API 同步远端（不 force push）。")
            base_sha = find_sync_base_commit(self.root, self.client, self.log)
            if base_sha:
                shas = [
                    line.strip()
                    for line in git_output(
                        self.root,
                        ["log", "--reverse", "--format=%H", f"{base_sha}..HEAD"],
                    ).splitlines()
                    if line.strip()
                ]
            else:
                shas = [sha for sha in (feature_sha, version_sha) if sha]

            commits: list[tuple[str, list[str]]] = []
            seen: set[str] = set()
            for sha in shas:
                if sha in seen:
                    continue
                seen.add(sha)
                commits.append((sha, changed_paths(self.root, sha)))
            sync_commits_via_api(self.root, self.client, commits, self.log)
        else:
            self.log("git push 成功。")
        advance("同步远端 main")

        if not cfg.create_release or self.client is None:
            self.log("未创建 Release。")
            advance("创建 Release")
            advance("上传资产")
            advance("核对发布结果")
            return

        try:
            self.client.get_release_by_tag(tag)
            raise ReleaseError(f"Release {tag} 已存在，为避免覆盖已停止。")
        except ReleaseError as exc:
            if "404" not in str(exc):
                raise

        release = self.client.create_release(tag, new, cfg.release_notes.strip())
        release_id = int(release["id"])
        self.log(f"Release 已创建：{release['html_url']}")
        advance("创建 Release")

        bundle = self.root / "src-tauri" / "target" / "release" / "bundle" / "nsis"
        assets = [
            f"HealthTrace_{new}_x64-setup.exe",
            f"HealthTrace_{new}_x64-setup.exe.sig",
            "latest.json",
        ]
        for name in assets:
            path = bundle / name
            if not path.exists():
                raise ReleaseError(f"缺少发布资产：{path}")
            self.client.upload_asset(release_id, name, path.read_bytes())
            self.log(f"已上传：{name}")
        advance("上传资产")

        result = self.client.get_release_by_tag(tag)
        states = {item["name"]: item["state"] for item in result.get("assets", [])}
        for name in assets:
            if states.get(name) != "uploaded":
                raise ReleaseError(f"资产未确认上传：{name}（状态：{states.get(name)}）")
        self.log("发布完成，三个资产均已确认 uploaded。")
        advance("核对发布结果")
