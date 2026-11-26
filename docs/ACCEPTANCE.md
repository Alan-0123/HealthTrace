# 验收记录（V1.0.0 · 2026-11-20）

本文档记录「康迹 HealthTrace」按需求文档逐阶段验收的**实际执行结果**。
所有结论均来自可复现的命令或测试，未通过验证的事项如实标注。

## 一、验证环境

| 项 | 值 |
| --- | --- |
| 系统 | Windows 11（x86_64-pc-windows-msvc，MSVC 2022 BuildTools） |
| Rust | rustc 1.98.0 |
| Node / pnpm | 22.22.2 / 11.22.0 |
| 关键依赖 | rusqlite 0.40.2 · libsqlite3-sys 0.38.2（`bundled-sqlcipher-vendored-openssl`）· openssl-src 300.6.1+3.6.3 · Tauri 2.7.x |

依赖证据：`src-tauri/Cargo.lock` 中 `libsqlite3-sys` 与 `openssl-src` 均被锁定，
SQLCipher 与 OpenSSL **静态编译进可执行文件**，未链接系统 SQLite。

## 二、自动化测试结果

执行：`cd src-tauri && cargo test -- --test-threads=1`

```
running 16 tests
test backup_container_roundtrip ... ok
test change_password_rekeys_database_and_vault ... ok
test database_is_encrypted_and_rejects_wrong_password ... ok
test delete_import_job_removes_unconfirmed_candidate ... ok
test dictionary_v2_and_category_disambiguation ... ok
test legacy_long_password_can_unlock ... ok
test master_key_derivation_is_deterministic_and_salt_bound ... ok
test parser_extracts_lab_items_and_abnormal_status ... ok
test parser_handles_ocr_spaced_chinese_and_two_columns ... ok
test parser_handles_real_blood_report ... ok       （22/22 项）
test parser_handles_real_urine_report ... ok       （25/25 项）
test password_policy_rejects_weak_passwords ... ok
test report_file_encryption_roundtrip_and_tamper_detection ... ok
test sqlcipher_is_compiled_in ... ok   （打印 PRAGMA cipher_version = 4.14.0 community）
test vault_path_traversal_is_blocked ... ok
test workspace_initialize_lock_and_unlock_flow ... ok

test result: ok. 16 passed; 0 failed
```

测试覆盖的断言要点：

1. `PRAGMA cipher_version` 非空 → **SQLCipher 实际生效**（4.14.0 community）。
2. 创建加密库后，正确密钥可重开并读到数据；错误密钥返回 `WRONG_PASSWORD`。
3. 数据库文件头**不是** `SQLite format 3` 明文格式。
4. AES-256-GCM 文件加密：加解密往返一致；篡改 1 字节即解密失败；错误密钥、错误 AAD 均失败。
5. Argon2id 派生确定性：同密码同盐同密钥；库密钥 ≠ 文件密钥；换盐换密钥。
6. 主密码策略：创建时必须为 8 位（不超过 8 位）；纯数字、不足 8 位、超过 8 位均拒绝；解锁旧库不校验长度，历史长密码仍可解锁。
7. 备份容器：生成 → 校验（数据库可用当前密钥打开）→ 暂存恢复（库与报告密文都展开）；错误密钥校验失败。
8. 工作区流程：未初始化解锁报 `DB_NOT_INITIALIZED` → 弱密码拒绝 → 初始化后 meta.json **不含主密码** → 锁定后任何命令返回 `DB_LOCKED` → 错误密码 `WRONG_PASSWORD` → 正确密码解锁 → 重复初始化 `ALREADY_INITIALIZED` → 字典已内置 ≥ 20 个标准项目。
9. 解析器：从中文检验单文本提取项目/结果/单位/参考范围，页眉字段（电话等）不误判；异常判定 high/low/normal/阴阳性正确。
10. 路径穿越：`../`、子目录、绝对路径、非 `.bin` 一律拒绝。
11. 血常规/尿常规版式：代号在前、特殊缩写、单位并入范围、定性结果、↑/↓、双栏合并行、OCR 中文逐字空格均能解析。
12. 字典 v2：血常规 22 项、尿常规 25 项完整覆盖；血常规/尿常规同代号 WBC/RBC 按报告类型正确消歧。详见 `docs/REPORT_FORMAT_OPTIMIZATION.md`。
13. 修改密码：错误当前密码、不合规新密码均拒绝且不改动状态；成功后盐更新、报告密文换新密钥、旧密钥/旧密码失效、当前会话保持解锁。
14. 旧库兼容：用 12 位密码创建的数据库，新版本仍可原密码解锁。
15. 导入记录删除：删除任务时未确认候选与检测项目级联清理；已确认报告不受影响。
16. 检查日期：解析与展示支持 `YYYY-MM-DD HH:mm:ss`，优先取标本采样时间，兼容历史 date-only 数据。

前端验证：

- `pnpm typecheck`（vue-tsc，TypeScript strict）→ 0 错误。
- `pnpm build`（Vite）→ 构建成功，产物已内嵌。
- 静态扫描：`src/` 无 `localStorage`/`sessionStorage`/`IndexedDB`/`document.cookie`、无 `fetch`/`XMLHttpRequest`/`WebSocket`、无 SQL 语句；`src-tauri/src/` 无 HTTP 客户端。

运行冒烟（Windows 桌面）：

- 启动 `target/debug/health-trace.exe` → 进程存活，自动创建
  `%APPDATA%\com.healthtrace.desktop\{vault,backups}`。
- 通过 WebView2 调试协议读取实际 DOM：标题「康迹 HealthTrace」，
  初始化页完整渲染（品牌区、隐私要点、主密码/确认输入、强度提示、警示语）。
- 未初始化状态下不创建 `meta.json`/数据库，首启体验正确。
- 结果查看器：PDF 与图片统一为“视口 + 内容层”；缩放保持原始宽高比，支持滚轮围绕指针缩放、
  拖拽平移、双击/按钮适应窗口；平移边界保证至少 72px 内容可见。PDF 按 `zoom × DPR` 重新渲染
  （最大画布边长 6000px），缩放仅作用于显示层，不改变原始文件。

## 三、需求文档「最终安全验收清单」逐项对照

| 检查项 | 结论 | 证据 |
| --- | --- | --- |
| 应用完全离线运行 | ✅ | 前后端均无网络调用；OCR 用系统内置引擎 |
| 前端不用 localStorage/IndexedDB 存健康数据 | ✅ | 静态扫描为空；Pinia 无持久化插件 |
| 前端不直接操作 SQLite | ✅ | 无 tauri-plugin-sql；无 SQL 字符串 |
| 所有 CRUD 走 Rust Commands | ✅ | `src/api/*.ts` 仅 `call()→invoke()` |
| SQLite 实际运行 SQLCipher | ✅ | 测试断言 cipher_version=4.14.0 |
| 已验证 PRAGMA cipher_version | ✅ | 同上；运行时打开连接亦强制校验，缺失即拒绝启动 |
| 错误密码不能解锁 | ✅ | 集成测试断言 `WRONG_PASSWORD` |
| 普通SQLite 不能直接读取 | ✅ | 文件头非 `SQLite format 3`；错误密钥 hmac check failed |
| 主密码不落盘 | ✅ | meta.json 断言不含密码；仅存盐与 KDF 参数 |
| 密钥不出现在日志中 | ✅ | 代码无密钥日志输出；测试断言 meta.json 内容 |
| PDF 和图片均加密保存 | ✅ | `store_encrypted` 仅写 HTF1 密文；GCM 往返测试 |
| OCR 缓存及临时数据保护 | ✅ | 候选 raw_text 只存于加密库；OCR 在内存流完成；预览不落盘 |
| 家庭成员数据隔离 | ✅ | 所有查询 SQL 以 member_id 为条件；删除成员前强制处置报告 |
| 未复核 OCR 数据不进正式结果 | ✅ | 候选表与结果表物理分离，仅 `confirm_candidate` 写入 confirmed 项 |
| 备份文件受加密保护 | ✅ | HTBAK1 容器整体 AES-256-GCM；错误密钥校验失败测试 |
| 数据库和附件能完整恢复 | ✅ | 备份往返测试：库+文件展开、可打开 |
| Capabilities 最小权限 | ✅ | 仅 `core:default` + `dialog:allow-open` |
| 没有未授权网络请求 | ✅ | 静态扫描 + CSP `default-src 'self'` |

## 四、阶段验收对照

| 阶段 | 验收要求 | 状态 |
| --- | --- | --- |
| 一：骨架与加密基础 | 初始化/解锁/错误密码/锁定、SQLCipher 实证、前端无明文持久化 | ✅（测试 + 冒烟） |
| 二：UI 与成员管理 | 布局完整、成员 CRUD、切换、数据隔离 | ✅（UI 渲染经 DOM 验证；隔离由 SQL 保证） |
| 三：报告与文件加密 | 导入/预览/详情、磁盘无明文副本、哈希关联 | ✅（加密存储与受控解密实现并测试） |
| 四：OCR 与复核 | 本地识别、失败可手录、未复核不入库、不阻塞主线程 | ✅（`spawn_blocking`；OCR 依赖系统语言包，见限制） |
| 五：统计与异常 | 历史趋势、单位不混合、参考范围展示、点击关联报告 | ✅（单位分组 + mixed_unit_note；图表数据来自真实库） |
| 六：安全完善 | 自动锁定、备份/恢复、完整性校验 | ✅（锁定流程测试 + 备份往返测试） |
| 七：Windows 打包 | NSIS 安装包、图标、版本、离线运行 | ✅（见下方产物） |

### 打包产物（2026-11-20 实测）

- 命令：`pnpm tauri build`（Rust release 编译约 18 分钟，含 SQLCipher/OpenSSL 静态编译）
- 可执行文件：`src-tauri/target/release/health-trace.exe`
- 安装包：`src-tauri/target/release/bundle/nsis/HealthTrace_1.0.0_x64-setup.exe`（6.15 MiB）
- release 版独立运行验证：不依赖 dev server，加载内嵌资源 `http://tauri.localhost/`，
  通过调试协议读取 DOM 确认解锁页完整渲染，进程无错误输出。

## 五、已知限制与如实声明

1. **OCR 语言包**：使用 Windows 系统自带 OCR（`Windows.Media.Ocr`）。若系统未安装中文（简体）语言包，图片/扫描件识别不可用；此时系统会在导入页明确提示，并保留人工录入路径。文本层 PDF 不受影响。
2. **解析为尽力而为**：不同医院版式差异大，解析器针对"名称 结果 单位 参考范围"列式布局优化，识别结果必须经复核页人工确认。
3. **扫描版 PDF**：仅能抽取采用 DCTDecode（JPEG）编码的内嵌图像逐页 OCR；矢量渲染型扫描件或 FlateDecode 原始位图暂不支持，会引导人工录入。
4. **内存态风险**：解锁期间明文与密钥存在于进程内存，本地加密无法防御内存抓取（详见 docs/SECURITY.md 第 8 节）。
5. **主密码**：不支持找回；本版本未提供"修改主密码"入口（需求文档未要求），如需更换需通过恢复流程处理。
6. **诊断边界**：系统不进行任何疾病诊断，异常标记仅依据报告参考范围。

## 六、复验命令

```bash
pnpm typecheck                       # 前端严格类型检查
pnpm build                           # 前端构建
cd src-tauri && cargo test           # 9 项安全与业务测试
cd src-tauri && cargo build          # 调试可执行文件
pnpm tauri dev                       # 开发模式运行
pnpm tauri build                     # 生成 NSIS 安装包
```
