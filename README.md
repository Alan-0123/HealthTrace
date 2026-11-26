# 康迹 HealthTrace

> 记录每一次检测，关注每一份健康。

家庭体检报告本地管理系统（Windows 桌面应用）。导入医院出具的 PDF / 图片报告，本地识别、人工复核后入库，按成员管理历史指标并查看趋势。

**隐私是底线**：数据库使用 SQLCipher 加密，报告原始文件与备份使用 AES-256-GCM 独立加密，全程离线，不含任何网络请求。

---

## 技术栈

| 层 | 技术 |
| --- | --- |
| 前端 | Vue 3 + TypeScript（strict）+ Vite + Pinia + Vue Router + Element Plus + ECharts / vue-echarts |
| 桌面 | Tauri v2（Rust） |
| 数据库 | SQLite + SQLCipher（`rusqlite` + `libsqlite3-sys` 的 `bundled-sqlcipher-vendored-openssl` 特性） |
| 加密 | Argon2id（密钥派生）、AES-256-GCM（文件/备份）、zeroize（密钥清零） |
| PDF | `pdf-extract`（文本层）、`lopdf`（页数/内嵌图像）、`pdfjs-dist`（内存渲染预览） |
| OCR | Windows 系统内置 `Windows.Media.Ocr`（离线，无需联网） |

前端不直接访问数据库、不执行 SQL，所有读写在 Rust 命令层完成。

## 开发运行

```bash
pnpm install          # 安装前端依赖
pnpm tauri dev        # 开发模式（首次会编译 SQLCipher/OpenSSL，耗时较长）
pnpm typecheck        # TypeScript 严格模式检查
pnpm build            # 仅构建前端产物
pnpm tauri build      # 打包 Windows 安装包（NSIS）
```

Rust 侧单独验证：

```bash
cd src-tauri
cargo test            # 安全内核与解析器测试
cargo build           # 编译桌面程序
```

## 首次使用

1. 启动应用 → 创建主密码（恰好 8 位，不超过 8 位，至少包含字母与数字/符号两类）。
2. 进入「家庭成员」新增建档对象（身份证号等敏感信息不采集）。
3. 进入「报告导入」选择成员与报告文件 → 导入识别。
4. 在「识别复核」页对照左侧原始报告逐项核对 → 「全部确认并保存」。
5. 在「统计分析」查看指标趋势，在「异常追踪」集中查看超出参考范围的结果。
7. 在「数据备份」定期创建加密备份；「报告导入 → 导入任务记录」可删除不需要的记录。

> 主密码不会保存在任何位置。**遗失主密码且无可用备份时，数据无法恢复**，系统不提供明文找回。

## 目录结构

```
health-trace/
├── src/                          # Vue 前端
│   ├── api/                      # invoke 统一封装（唯一通信入口）
│   ├── components/               # 通用组件（图表、预览、图标、卡片）
│   ├── layouts/MainLayout.vue    # 左侧导航 + 顶部栏
│   ├── router/                   # 路由与解锁守卫
│   ├── stores/session.ts         # 仅保存解锁状态与当前成员（无持久化）
│   ├── styles/theme.css          # 医疗蓝白设计令牌
│   ├── types/                    # 与 Rust DTO 一一对应
│   ├── utils/                    # 格式化、提示、ECharts 注册
│   └── views/                    # 12 个页面
├── src-tauri/
│   ├── src/
│   │   ├── commands/             # Tauri 命令（IPC 边界）
│   │   ├── database/             # 连接、迁移、仓储层
│   │   ├── services/             # 文件/PDF/OCR/解析/备份
│   │   ├── security/             # Argon2id + AES-256-GCM
│   │   ├── models/               # 前后端 DTO
│   │   ├── errors/               # 统一错误码
│   │   └── state.rs              # 会话与密钥生命周期
│   ├── capabilities/default.json # 最小权限（仅 core + 文件选择器）
│   └── tauri.conf.json           # CSP、窗口、打包配置
├── docs/                         # 架构与安全说明、验收记录
└── tests/                        # 手工验收样例（样例检验单文本）
```

后端自动化测试位于 `src-tauri/tests/security_core.rs`（9 项，覆盖加密、解锁、备份、解析与路径安全）。

## 数据存放位置

`%APPDATA%\com.healthtrace.desktop\`（可由「系统设置」查看实际路径）

| 文件/目录 | 内容 | 是否加密 |
| --- | --- | --- |
| `healthtrace.db` | 全部结构化数据 | SQLCipher 密文 |
| `meta.json` | Argon2id 参数与随机盐 | 公开元数据，不含密钥 |
| `vault/*.bin` | 报告原始文件（UUID 命名） | AES-256-GCM 密文 |
| `backups/*.htbak` | 完整备份容器 | AES-256-GCM 密文 |
| `staging/` | 恢复校验临时目录（用后即删） | 仅存放密文 |

### 用 Navicat 等工具查看数据（明文副本导出）

库使用 Argon2id 自定义派生的 SQLCipher **原始密钥**，Navicat 无法用主密码直接连接。

**方式一（推荐）**：在软件「系统设置 → 导出明文副本」输入当前主密码，
选择保存位置即可。导出前会二次确认，且禁止写入数据目录。

**方式二（命令行）**：用本项目自带的导出工具：

```powershell
cd src-tauri
$env:HT_PASSWORD = "你的主密码"   # 也可作为第一个命令行参数传入
cargo run --release --example export_plain -- "" "C:\temp\healthtrace_plain.db"
```

导出时禁止写入数据目录，且拒绝错误密码。明文副本含全部健康数据，用完请立即彻底删除
（不要留在同步盘或备份目录）。

## 安全边界（请如实理解）

- 本地加密无法防御具备系统权限的内存抓取；应用解锁期间明文会短暂存在于进程内存。
- OCR 与解析为尽力而为：中文报告版式差异极大，识别结果必须人工复核。
- 异常标记只依据报告给出的参考范围计算，**不构成医学诊断**。
- 不同医院/检测方法的参考范围与单位可能不同，系统不做不可靠的单位换算，单位不同的数据分组展示。
- 备份密钥由主密码派生，更换主密码后旧备份将无法解密。

## 文档

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — 架构、数据模型、命令清单
- [docs/SECURITY.md](docs/SECURITY.md) — 加密方案、密钥生命周期、威胁边界
- [docs/ACCEPTANCE.md](docs/ACCEPTANCE.md) — 分阶段验收与安全检查清单的实际结果
- [docs/REPORT_FORMAT_OPTIMIZATION.md](docs/REPORT_FORMAT_OPTIMIZATION.md) — 血常规/尿常规真实版式适配与差距分析
