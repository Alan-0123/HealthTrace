# 架构说明

## 1. 总体分层

```
┌──────────────────────────────────────────────────────────────┐
│ 表现层  Vue 3 + TS strict + Element Plus + ECharts           │
│  · 12 个页面（解锁/首页/成员/报告/导入/复核/详情/统计/异常/档案/备份/设置）
│  · Pinia 仅保存：解锁状态、成员列表、当前成员 ID（无持久化）
└───────────────┬──────────────────────────────────────────────┘
                │  src/api/*.ts —— 唯一通信入口 call() → invoke()
┌───────────────▼──────────────────────────────────────────────┐
│ 命令层  src-tauri/src/commands/*                             │
│  · 参数 DTO 校验、成员范围校验、路径白名单                    │
│  · 统一返回 AppResult<T>，错误为 { code, message }            │
└───────────────┬──────────────────────────────────────────────┘
                │
┌───────────────▼──────────────────────────────────────────────┐
│ 业务层  src-tauri/src/services/*                             │
│  · file_service：导入校验、加密封装、受控解密、路径越界拦截    │
│  · pdf_service：文本层提取、页数、内嵌 JPEG 抽取               │
│  · ocr_service：Windows 本地 OCR（离线）                      │
│  · parser：文本 → 候选项目（名称/结果/单位/参考范围/置信度）   │
│  · backup_service：加密备份容器生成、校验、暂存恢复            │
└───────────────┬──────────────────────────────────────────────┘
                │
┌───────────────▼──────────────────────────────────────────────┐
│ 存储层  database/{connection, migrations, repository/*}       │
│  · SQLCipher 连接与 PRAGMA key（先于任何读写）                 │
│  · 迁移版本管理 schema_migrations                             │
│  · 仓储函数：member / report / candidate / statistics /        │
│    dictionary / backup / config                              │
└──────────────────────────────────────────────────────────────┘
```

## 2. 数据模型（ER 关系）

```
family_member 1 ─── n medical_report 1 ─── n examination_result
      │                    │                      │
      │                    │ 1                    │ n
      │                    └── n report_file      └── 1 examination_item
      │                                                │
      │ 1                                              │ n
      ├── n report_candidate 1 ── n report_candidate_item
      │                                   └── standard_item_id → examination_item
      ├── n health_reminder
      └── n report_import_job （1 ─ 1 report_candidate）

examination_item n ── 1 examination_category
backup_record    独立审计表
system_config    非敏感配置（键值）
schema_migrations 结构版本
```

要点：

- `examination_result.member_id` 与 `report_id` 同时落库，统计查询无需跨表回溯源成员，且便于按成员强隔离。
- `report_candidate*` 与 `examination_result` **物理分离**：候选表的任何数据都不会自动进入正式结果，只有 `confirm_candidate` 会把 `confirmed = 1` 的项目写入正式表。
- `medical_report.file_hash`（明文 SHA-256）在同一成员下唯一，用于阻止重复导入。
- 删除策略：`report → result/file` 级联删除；`family_member → medical_report` 为 RESTRICT，删除成员必须先显式选择报告处置方式。

## 3. 关键业务流程

### 3.1 解锁

```
用户输入主密码
 → meta.json 读取 salt 与 Argon2id 参数
 → Argon2id(password, salt) 派生 64 字节
 → 前 32 字节 PRAGMA key = "x'…'"（SQLCipher 原始密钥）
 → PRAGMA cipher_version 必须非空，否则拒绝运行
 → SELECT count(*) FROM sqlite_master 触发真实解密（错误密码在此失败）
 → 读取 system_config 中的自动锁定设置 → 进入首页
```

### 3.2 导入与复核

```
选择成员 + 文件
 → 校验扩展名与文件头魔数（PDF/JPG/PNG），限制 64 MB
 → 明文 SHA-256 查重（同成员已存在则跳过）
 → AES-256-GCM 加密写入 vault/<uuid>.bin，创建 report_import_job
 → 文本层可提取 → 直接解析；否则抽取内嵌 JPEG → 本地 OCR
 → parser 生成候选项目（含置信度、页码、原文）
 → 写入 report_candidate / report_candidate_item（待复核）
 → 用户在复核页对照左侧预览逐项修改/确认
 → confirm_candidate：事务内创建报告 + 文件关联 + 写正式结果 + 状态流转
```

### 3.3 备份与恢复

备份：`VACUUM INTO` 导出加密库快照（含 WAL 中已提交数据）+ 全部 vault 密文，打包为条目流后用 AES-256-GCM 再加密成单一 `.htbak`。

恢复：解密 → 解析条目 → 暂存目录验证数据库可用当前主密码打开 → 关闭连接 → 旧数据改名 `.bak-时间戳` → 写入新数据 → 重新解锁；任一环节失败回滚。

## 4. 命令清单

| 分类 | 命令 |
| --- | --- |
| 认证 | `get_app_status` `init_database` `unlock_database` `lock_database` `set_auto_lock` `change_password` |
| 成员 | `get_family_members` `create_family_member` `update_family_member` `delete_family_member` |
| 报告 | `get_report_list` `get_report_detail` `update_report` `delete_report` `get_report_file` `get_report_filter_options` |
| 导入 | `import_medical_report` `get_import_jobs` `delete_import_job` `get_ocr_availability` |
| 复核 | `get_candidate` `get_candidate_file` `get_pending_candidates` `update_candidate_header` `update_candidate_item` `add_candidate_item` `delete_candidate_item` `set_candidate_item_confirmed` `confirm_candidate` `discard_candidate` |
| 字典 | `get_exam_categories` `get_exam_items` |
| 统计 | `get_dashboard_summary` `get_indicator_options` `get_indicator_trend` `get_stats_overview` `get_health_archive` `get_abnormal_list` `get_abnormal_detail` |
| 提醒 | `get_reminders` `create_reminder` `delete_reminder` |
| 备份 | `get_backup_status` `get_backup_records` `create_backup` `verify_backup` `restore_backup` |
| 设置 | `get_settings` `update_settings` |

统一响应：成功返回 DTO；失败返回 `{ "code": "...", "message": "..." }`。
错误码：`DB_LOCKED` `SESSION_EXPIRED` `WRONG_PASSWORD` `DB_NOT_INITIALIZED` `ALREADY_INITIALIZED` `VALIDATION_ERROR` `NOT_FOUND` `CONFLICT` `PATH_DENIED` `CRYPTO_ERROR` `IO_ERROR` `PDF_ERROR` `OCR_ERROR` `UNSUPPORTED` `DB_BUSY` `INTERNAL_ERROR`。

## 5. 页面与路由

| 路由 | 页面 | 说明 |
| --- | --- | --- |
| `/unlock` | 解锁 / 初始化 | 模式由 `meta.json` 是否存在决定 |
| `/dashboard` | 首页 | 统计卡片、趋势、类型分布、最近报告、异常提醒、备份状态 |
| `/members` | 家庭成员 | CRUD、切换、删除时报告处置策略 |
| `/reports` | 报告管理 | 多条件筛选、分页、编辑、删除 |
| `/reports/:id` | 报告详情 | 左预览右结构化结果，双栏对应 |
| `/import` | 报告导入 | 三步式导入 + 任务记录 |
| `/review/:candidateId` | 识别复核 | 左预览右候选项目，逐项确认 |
| `/statistics` | 统计分析 | 指标趋势 + 年度/类型/医院/异常排行 |
| `/abnormal` | 异常追踪 | 异常清单 + 抽屉内历史趋势 |
| `/archive` | 健康档案 | 资料卡、时间轴、体检提醒 |
| `/backup` | 数据备份 | 备份、校验、恢复、记录 |
| `/settings` | 系统设置 | 自动锁定、目录、安全说明、版本 |

## 6. 开发阶段与状态

| 阶段 | 内容 | 状态 |
| --- | --- | --- |
| 一 | 骨架 + SQLCipher 加密基础（初始化/解锁/错误密码/锁定） | 已完成并实证 |
| 二 | UI 框架 + 家庭成员管理 + 成员隔离 | 已完成 |
| 三 | 报告管理 + 文件加密 + 受控预览 | 已完成 |
| 四 | 本地 OCR + 候选数据 + 人工复核 | 已完成；支持血常规/尿常规双栏版式、定性结果与列式 OCR 重组（OCR 依赖系统语言包） |
| 五 | 统计分析与异常追踪 | 已完成 |
| 六 | 自动锁定、备份恢复、安全完善 | 已完成 |
| 七 | Windows 打包配置 | 已完成：`pnpm tauri build` 产出 `HealthTrace_1.0.0_x64-setup.exe`（6.15 MiB），release 版独立运行与页面渲染已实测 |
