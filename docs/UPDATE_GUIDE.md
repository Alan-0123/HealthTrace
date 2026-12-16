# 康迹 HealthTrace 更新说明

本文说明两件事：

1. **开发者如何发布新版本代码与安装包**
2. **使用者如何在本地软件里更新到新版本**

当前版本：`1.2.0`
当前更新源：`https://github.com/Alan-0123/HealthTrace/releases/latest/download/latest.json`

---

## 一页速查

### 使用者

```text
系统设置 → 版本信息 → 检查更新 → 立即更新 → 自动重启
```

### 开发者

```bash
# 1. 三个文件里把版本号改大
# package.json
# src-tauri/Cargo.toml
# src-tauri/tauri.conf.json

# 2. 带签名构建
TAURI_SIGNING_PRIVATE_KEY="C:/Users/Micro/.tauri/healthtrace.key" pnpm tauri build

# 3. 生成 latest.json
pnpm release:latest

# 4. 上传到 GitHub Release
# setup.exe
# setup.exe.sig
# latest.json
```

---

## 一、使用者：如何更新本地软件

### 1. 从旧版本升级到 1.2.0

旧版本 `1.0.0` 没有内置更新器，需要先手动安装一次带更新器的版本；也可以直接从 GitHub Release 下载最新版 `1.2.0` 安装。

下载：

```text
https://github.com/Alan-0123/HealthTrace/releases/latest
```

下载文件：

```text
HealthTrace_1.2.0_x64-setup.exe
```

直接运行安装包即可。**不需要先卸载旧版本**。

已安装 `1.0.7` 及以后版本的用户，可以直接在应用内检查更新到 `1.2.0`。

### 2. 以后如何更新

从 `1.0.1` 开始：

1. 打开康迹 HealthTrace；
2. 进入「系统设置」；
3. 找到「版本信息」卡片；
4. 点击「检查更新」；
5. 发现新版本后，点击「立即更新」；
6. 等待下载和安装完成；
7. 应用会自动重启到新版本。

补充说明：从 `1.0.2` 起，软件启用了单实例保护。重复点击启动时，不会再打开新窗口，只会提示：

```text
软件已启动，请勿重复启动
```

同时会把已经打开的主窗口切换到前台。

补充说明：从 `1.0.3` 起，原生窗体标题栏会跟随「浅色 / 深色 / 跟随系统」主题切换，不再固定为白色。

补充说明：从 `1.0.4` 起，检查字典的导出弹窗改为紧凑卡片式布局，并随应用主题自动切换配色。

补充说明：从 `1.0.5` 起，检查字典 JSON 改为嵌套树形结构，项目支持排序值，数据库自动升级到 v10。

补充说明：从 `1.0.6` 起，报告解析支持 `IFN-α / IL-1β / IFN-γ / TNF-α` 等含希腊字母的细胞因子代号，并可关联到检查字典。

补充说明：从 `1.0.7` 起，检查字典列表的“类型”“分类”列宽微调，避免文字折行。

补充说明：从 `1.0.8` 起，检查字典列表列宽按用户反馈再次调整，加宽缩写、别名、单位、参考范围与分类列。

### 3. 更新时会发生什么

| 项目 | 是否影响 |
|---|---|
| 数据库 | 不影响，保留原数据 |
| 报告文件 | 不影响，保留原文件 |
| 主密码 | 不变 |
| 软件设置 | 保留 |
| 程序文件 | 覆盖为新版本 |

安装模式是 `currentUser`，程序安装在当前用户目录下，数据仍在：

```text
C:\Users\Micro\AppData\Roaming\com.healthtrace.desktop\
```

### 4. 如果提示“当前已是最新版本”

说明本地版本大于或等于 GitHub Release 上的版本。

可以检查：

```text
系统设置 → 版本信息 → 应用版本
```

例如当前应为：

```text
1.2.0
```

### 5. 如果更新失败

常见原因与处理：

| 现象 | 原因 | 处理 |
|---|---|---|
| 检查更新失败 | 网络无法访问 GitHub | 检查网络；稍后重试；或从 Release 页手动下载安装 |
| 下载很慢或中断 | GitHub 对象存储连接不稳定 | 重试；或从浏览器下载后手动安装 |
| 安装后没变化 | 安装包版本没有升高 | 确认发布时三处版本号都已修改 |
| 提示签名校验失败 | 安装包签名与内置公钥不匹配 | 不要继续安装，联系开发者重新出包 |

---

## 二、开发者：如何发布新版本

### 1. 发布前检查清单

| 检查项 | 要求 |
|---|---|
| 代码已提交 | `git status` 干净 |
| 已推送 GitHub | `origin/main` 与本地一致 |
| 版本号已升高 | 三处文件必须一致 |
| Rust 工具链 | >= 1.90 |
| 私钥存在 | `C:\Users\Micro\.tauri\healthtrace.key` |
| 后端测试 | 61 项通过 |
| 前端类型检查 | `vue-tsc --noEmit` 通过 |
| 仓库公开 | 私有仓库会导致匿名更新 404 |

### 2. 修改版本号

必须同时修改三个文件：

| 文件 | 字段 |
|---|---|
| `package.json` | `version` |
| `src-tauri/Cargo.toml` | `[package] version` |
| `src-tauri/tauri.conf.json` | `version` |

例如从 `1.1.0` 升到 `1.2.0`：

```json
"version": "1.2.0"
```

不要只改一个文件。Updater 判断是否有新版本，依据的是应用内置版本与 `latest.json` 的版本比较。

### 3. 构建带签名的安装包

需要传入签名私钥：

```bash
TAURI_SIGNING_PRIVATE_KEY="C:/Users/Micro/.tauri/healthtrace.key" pnpm tauri build
```

本机 cargo 需要绕过代理时：

```bash
NO_PROXY="*" no_proxy="*" TAURI_SIGNING_PRIVATE_KEY="C:/Users/Micro/.tauri/healthtrace.key" pnpm tauri build
```

构建完成后会生成：

```text
src-tauri/target/release/bundle/nsis/HealthTrace_<版本>_x64-setup.exe
src-tauri/target/release/bundle/nsis/HealthTrace_<版本>_x64-setup.exe.sig
```

### 4. 构建时的已知问题

如果看到：

```text
SAFE_DELETE_BULK_CONFIRM_REQUIRED
dist/assets 文件数超过阈值
```

说明 `dist/assets` 里旧构建产物太多。处理办法：

1. 把 `dist/assets` 移到项目外或 `.workbuddy/old-dist-assets/`；
2. 新建空的 `dist/assets`；
3. 重新执行构建命令。

注意：这只涉及构建产物，不影响源码。

### 5. 生成 latest.json

构建成功后运行：

```bash
pnpm release:latest
```

脚本位置：

```text
tools/release/make-latest-json.mjs
```

它会生成：

```text
src-tauri/target/release/bundle/nsis/latest.json
```

内容大致为：

```json
{
  "version": "1.0.1",
  "notes": "更新说明",
  "pub_date": "发布时间",
  "platforms": {
    "windows-x86_64": {
      "signature": "签名内容",
      "url": "安装包下载地址"
    }
  }
}
```

默认下载地址指向：

```text
https://github.com/Alan-0123/HealthTrace/releases/download/v<版本>/HealthTrace_<版本>_x64-setup.exe
```

### 6. 发布 GitHub Release

创建 Release，标签用：

```text
v<版本>
```

例如：

```text
v1.0.1
```

上传三个文件：

```text
HealthTrace_1.0.1_x64-setup.exe
HealthTrace_1.0.1_x64-setup.exe.sig
latest.json
```

发布后，更新器会读取：

```text
https://github.com/Alan-0123/HealthTrace/releases/latest/download/latest.json
```

注意：GitHub 仓库必须是**公开**的。私有仓库下，未登录用户访问下载链接会得到 404，自动更新无法工作。

---

## 三、签名密钥说明

### 密钥位置

| 文件 | 位置 | 能否提交 |
|---|---|---|
| 私钥 | `C:\Users\Micro\.tauri\healthtrace.key` | **绝对不能** |
| 公钥 | `C:\Users\Micro\.tauri\healthtrace.key.pub` | 可以 |
| 内置公钥 | `src-tauri/tauri.conf.json` | 已写入，可以提交 |

### 注意事项

- 私钥用于给安装包签名；
- 公钥写进应用，用来验证安装包；
- 私钥丢失后，已安装用户无法验证你后续发布的新版本；
- 建议把私钥备份到一个安全位置，但不要放进项目仓库。

生成新密钥的命令：

```bash
pnpm tauri signer generate -w "C:/Users/Micro/.tauri/healthtrace.key" --ci
```

只有**还没有老用户**时才建议重新生成密钥。已经有用户后换密钥，老用户会更新失败。

---

## 四、代码回滚

项目每次功能批次前都会打 tag。自动更新接入前的回滚点是：

```text
v1.0.0-pre-auto-updater-20261128
```

查看本地 tag：

```bash
git tag --list
```

查看当前改动：

```bash
git status
git diff
```

优先用 `git restore` 恢复单个文件。例如：

```bash
git restore src/views/settings/SettingsView.vue
```

除非已明确备份，否则不要直接执行 `git reset --hard`。

---

## 五、数据库兼容提醒

`1.0.1` 包含数据库 v9 迁移。首次启动新版时会自动升级本地数据库结构。

升级前建议备份：

```text
C:\Users\Micro\AppData\Roaming\com.healthtrace.desktop\healthtrace.db
```

同时建议保留同目录下的：

```text
healthtrace.db-wal
healthtrace.db-shm
meta.json
```

只要应用标识 `com.healthtrace.desktop` 不变，数据库和报告文件都会保留。

---

## 六、当前版本状态

| 项目 | 状态 |
|---|---|
| 最新版本 | `1.2.0` |
| GitHub Release | `v1.2.0` |
| 自动更新端点 | 已配置 |
| 单实例启动 | 已启用 |
| 仓库可见性 | 公开 |
| 签名校验 | 已启用 |
| 旧版 1.0.0 | 需手动安装一次带更新器的版本 |
| 之后版本 | 支持应用内更新 |

补充说明：从 `1.0.9` 起，优化字典匹配。

补充说明：从 `1.1.0` 起，测试打包。

补充说明：从 `1.2.0` 起，设置页改版（左侧分类导航 + 右侧单页详情），新增自动备份策略、关闭窗口最小化到托盘、Ctrl+L 全局锁定快捷键、备份记录删除功能；数据库升级至 v12。
