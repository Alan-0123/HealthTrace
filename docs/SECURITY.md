# 安全设计

## 1. 密钥体系

| 材料 | 来源 | 存放位置 | 生命周期 |
| --- | --- | --- | --- |
| 主密码 | 用户输入 | 不落盘（前端输入框提交后立即清空） | 仅解锁瞬间存在于内存 |
| 随机盐（16 B） | `OsRng` 生成 | `meta.json`（公开） | 与数据同生命周期 |
| 派生材料（64 B） | Argon2id(password, salt) | 仅在内存 | 随 `Zeroizing` 在锁定时清零 |
| 数据库密钥（32 B） | 派生材料前 32 B | 内存 | 同上 |
| 文件密钥（32 B） | 派生材料后 32 B | 内存 | 同上 |
| 界面字号偏好 | 用户选择（90–130%） | 加密库 `system_config` | 仅控制显示缩放，不参与任何密钥派生 |

**主密码规则**：创建时必须为 **8 位**（不超过 8 位），且至少包含字母、数字、符号中的两类。
**创建/修改**时超过 8 位会被前端输入框和后端校验同时拒绝；**解锁**旧库时不校验长度，
历史上超过 8 位的原密码仍可正常解锁，避免因规则变更把用户锁在门外。

### 修改主密码

由于密钥由主密码派生，修改密码必须同时完成三件事：

1. 用当前密码验证身份（校验派生出的数据库密钥与会话密钥一致）；
2. SQLCipher `PRAGMA rekey` 原地重加密数据库，并更新 `meta.json` 中的随机盐；
3. 用新文件密钥重新加密 `vault/` 下全部报告密文，替换成功后才提交；失败时回滚数据库、元数据与报告文件。

修改成功后当前进程会话直接换成新密钥并保持解锁；其它已打开的窗口需要重新解锁。
**修改前创建的备份仍使用旧密码/旧密钥，必须用旧密码恢复**，请在修改前评估是否需要保留旧备份。

Argon2id 参数：`m = 65536 KiB (64 MiB)`、`t = 3`、`p = 1`、输出 64 B，版本 `0x13`。

`meta.json` 示例：

```json
{
  "app": "healthtrace",
  "formatVersion": 1,
  "kdf": "argon2id",
  "kdfParams": { "mCost": 65536, "tCost": 3, "pCost": 1, "outputLen": 64 },
  "salt": "<base64>",
  "createdAt": 1763000000000
}
```

该文件只包含公开参数，泄露它无法还原密码（仍需暴力破解 Argon2id）。

## 2. 数据库加密（SQLCipher）

- 通过 `rusqlite` + `libsqlite3-sys` 的 `bundled-sqlcipher-vendored-openssl` 特性编译，SQLCipher 与 OpenSSL 均静态编入可执行文件，不链接系统 SQLite。
- 连接建立顺序（严格）：`PRAGMA key = "x'<hex>'"` → `PRAGMA cipher_version` 校验 → 真实读取触发解密 → 设置 `foreign_keys` / `temp_store = MEMORY` / `secure_delete` / WAL。
- 使用**原始密钥**语法（`x'…'`），避免 SQLCipher 二次 KDF，也不把口令拼接进普通字符串。
- 若 `PRAGMA cipher_version` 为空（说明链接到普通 SQLite），直接拒绝运行，绝不退化为明文模式。
- `temp_store = MEMORY`：临时表与排序缓冲不落盘，避免明文中转文件。

错误密码的行为：SQLCipher 在首次读取时返回 `file is not a database`，后端映射为 `WRONG_PASSWORD`。

## 3. 报告文件加密（AES-256-GCM）

容器格式：

```
+--------+------------+---------------------------+
| "HTF1" | nonce (12B) | ciphertext + tag (16B)    |
+--------+------------+---------------------------+
```

- 每个文件独立随机 nonce（`OsRng`）。
- AAD 固定为 `healthtrace.report.file.v1`，防止跨用途密文替换。
- 文件名使用 UUID（`<uuid>.bin`），不使用患者姓名、项目名或身份证号。
- 导入流程为「读入内存 → 加密 → 写临时文件 → rename 原子改名」，磁盘不产生明文副本。
- 预览时由 Rust 解密并以 base64 传给前端，前端仅在内存中交给 pdf.js / `<img>` 渲染，不写入磁盘、不进浏览器存储。

路径安全：`resolve_in_vault` 拒绝含 `/`、`\`、`..` 或非 `.bin` 的标识，并对父目录做 `canonicalize` 比对，防止路径穿越读取任意文件。

## 4. 备份加密

```
"HTBAK1" | nonce(12B) | AES-256-GCM( archive )
archive = [kind u8][name_len u32][name][data_len u64][data] × N
kind: 1=数据库快照 2=报告密文 3=manifest(JSON)
```

- 数据库快照通过 `VACUUM INTO` 生成，仍是 SQLCipher 密文，且包含 WAL 中的已提交数据。
- 报告文件本身已是密文，容器再整体加密一次（双层保护）。
- 恢复前必须通过：结构校验 → GCM 认证（错误密钥/篡改会失败）→ 用当前数据库密钥实际打开快照。
- 恢复采用「旧数据改名 → 写入 → 失败回滚」，不会出现半恢复状态。

## 5. 会话与自动锁定

- `AppState` 持有 `Mutex<Session>`：`Connection`、`db_key`、`file_key`、`last_active_ms`。
- 每条业务命令都会刷新活跃时间；超过 `auto_lock_minutes`（默认 15，范围 1–240）后，后台线程每 10 秒检查一次并执行锁定，同时向前端发送 `ht://locked` 事件。
- 锁定动作：`db.take()`（关闭连接，WAL 正常收尾）→ 密钥 `Zeroizing` 丢弃 → 前端回到解锁页。
- 命令内部若检测到已超时，会直接返回 `SESSION_EXPIRED`，即使前端计时器被绕过也无法继续读取数据。

## 6. 前端约束

| 约束 | 落实方式 |
| --- | --- |
| 不使用 localStorage / sessionStorage / IndexedDB | 代码中无相关调用，Pinia 未启用任何持久化插件 |
| 不直接访问数据库 | 依赖中无 `tauri-plugin-sql`，无 `@tauri-apps/plugin-fs` 读写医疗文件 |
| 不执行 SQL | 无 SQL 字符串出现在 `src/` 中 |
| 不缓存医疗数据 | 页面组件卸载即丢弃；图表数据仅存于组件 ref |
| 最小权限 | `capabilities/default.json` 仅 `core:default` 与 `dialog:allow-open` |
| CSP | `default-src 'self'`；`connect-src 'self' ipc: http://ipc.localhost`；禁止 `object-src` |

## 7. 离线保证

- Rust 与前端均无 HTTP 客户端调用（依赖树无 `reqwest`/`ureq`，代码无 `fetch`）。
- OCR 使用系统内置 `Windows.Media.Ocr`，不下载模型、不调用在线接口。
- 无遥测、无日志上报、无自动云备份。

## 8. 威胁边界（如实声明）

本设计能抵御：

- 直接拷贝 `healthtrace.db` 或 `vault/*.bin` 后用普通工具查看（密文，无密钥不可读）。
- 使用普通 SQLite 打开数据库（无 SQLCipher 密钥，报 `not a database`）。
- 用错误主密码解锁（Argon2id + GCM 认证均会失败）。
- 备份文件被篡改（GCM tag 校验失败）。
- 越权路径读取（白名单 + canonicalize）。
- 长时间离开未锁屏导致他人操作（自动锁定 + 手动锁定）。

本设计**不能**抵御：

- 已获得当前用户会话权限的攻击者读取进程内存（解锁期间明文与密钥存在于内存）。
- 键盘记录器、屏幕录制、恶意输入法。
- 物理接触并配合内存转储工具的高级攻击。
- 用户主动导出截图、另存为明文等行为。

因此产品文档不宣称「绝对安全」，只声明「本地存储加密 + 最小权限 + 离线运行」。
