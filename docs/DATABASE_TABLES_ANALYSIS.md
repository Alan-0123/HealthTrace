# 康迹 HealthTrace 数据库表分析与写入时机

> 分析范围：`src-tauri/src/database/migrations.rs`（建表，当前版本 V3）与各仓储/命令层的全部写操作。
> 数据库为 SQLCipher 加密 SQLite，主键统一为 TEXT（UUID），时间戳为毫秒整数。

## 一、总览

| # | 表名 | 类别 | 数据来源 | 运行期是否会写入 |
|---|------|------|----------|------------------|
| 1 | schema_migrations | 系统 | 迁移机制 | 仅升级时 |
| 2 | system_config | 系统 | 迁移播种 + 设置页 | 是 |
| 3 | examination_category | 字典 | 迁移播种（9 类） | 否（只读） |
| 4 | examination_item | 字典 | 迁移播种（V1 24 项 + V2 40 项） | 否（只读） |
| 5 | family_member | 业务 | 成员管理页 | 是 |
| 6 | medical_report | 业务 | 仅「复核确认」流程 | 是 |
| 7 | report_file | 业务 | 仅「复核确认」流程 | 是 |
| 8 | examination_result | 业务 | 仅「复核确认」流程 | 是 |
| 9 | report_import_job | 业务 | 导入流程 | 是 |
| 10 | report_candidate | 业务 | 导入流程 | 是 |
| 11 | report_candidate_item | 业务 | 导入流程 + 复核页编辑 | 是 |
| 12 | health_reminder | 业务 | 统计页 | 是 |
| 13 | backup_record | 业务 | 备份流程 | 是 |

核心设计约束（来自代码注释与架构约定）：

- **候选数据与正式结果物理隔离**：`report_candidate / report_candidate_item` 是「待复核草稿区」，`examination_result` 是「正式结果区」。只有复核确认（`confirmed = 1`）的项目才会进入正式结果表。
- **字典表为公共参考数据**，不含任何个人医疗信息，只在迁移时播种，运行期只读。
- **成员隔离**：所有业务表带 `member_id`，删除成员前必须显式处置报告（`medical_report` 对成员是 `ON DELETE RESTRICT`）。

## 二、系统表

### 1. schema_migrations — 迁移版本记录

- **作用**：记录已应用的数据库结构版本号（当前 V1–V3），程序启动时据此决定是否执行增量迁移；若库版本高于程序支持版本则拒绝启动。
- **写入时机**：仅当迁移实际执行时写入一行（版本号 + 应用时间）。

### 2. system_config — 非敏感系统配置

- **作用**：键值对存储，**禁止存放密码、密钥**。已知键：`auto_lock_minutes`（自动锁定分钟数）、`backup_dir`（备份目录）、`confidentiality_notice_accepted`（隐私声明已接受）、`ui_font_scale`（界面字号 90–130%）。
- **写入时机**：
  - 首次建库（V1）播种三条默认值；
  - 设置页修改自动锁定 / 字号 / 备份目录时 upsert（`ON CONFLICT DO UPDATE`）；
  - 锁屏前修改自动锁定也会写入。

## 三、字典表（运行期只读）

### 3. examination_category — 检测项目分类

- **作用**：9 个固定分类：血常规、尿常规、肝功能、肾功能、血脂、血糖、电解质、影像检查、其他检查，带排序号。
- **写入时机**：仅 V1 迁移播种。运行期零写入。

### 4. examination_item — 检测项目字典

- **作用**：标准项目名 + 英文名 + 缩写 + 同义词（aliases，逗号分隔）+ 默认单位 + 结果类型（numeric/qualitative）。用于解析时把 OCR 出的项目名匹配到标准 ID（`standard_item_id`），也是趋势统计的指标维度。
- **写入时机**：仅迁移播种——V1 写入 24 个通用项目（ALT、肌酐、血糖、血常规四项等）；V2 补全血常规白细胞分项/红细胞指数 15 项 + 尿常规全套 25 项，并为 NEUT%/LYMPH% 补充别名。运行期零写入。

## 四、业务表

### 5. family_member — 家庭成员

- **作用**：成员档案（姓名、性别、生日、身高体重、血型、头像文件 ID、备注），是所有业务数据的隔离根。
- **写入时机**：
  - 新建成员：成员管理页「添加成员」（`create_family_member`）；
  - 更新：编辑资料（`update_family_member`）；
  - 删除：`delete_family_member`——但 `medical_report` 外键为 RESTRICT，存在报告时删除会被拒绝，必须先处置报告；成员删除会级联清理其候选数据、提醒、正式结果。

### 6. medical_report — 医疗报告主表

- **作用**：一份报告的正式档案：归属成员、报告名称（OCR 细分类型保留在此字段）、医院、检查类型（仅检验/影像/病理三类）、检查日期、文件去重哈希、导入/复核状态。
- **写入时机**：**唯一入口是复核确认**（`confirm_candidate`）——用户在复核页点「全部确认并保存」时，在同一事务内创建，状态直接为 `import_status=completed`、`review_status=confirmed`。**没有从零手写建报告的命令**，一切正式报告都源于候选数据。
- **更新时机**：详情页编辑报告（名称/医院/类型/日期/备注），同时会把该报告下所有 `examination_result.test_date` 同步为新的检查日期。
- **删除**：详情页删除报告，级联删除结果与文件记录（密文文件另行清理）。同成员 + 同文件哈希有唯一索引防重复导入。

### 7. report_file — 报告密文文件元数据

- **作用**：指向 vault 目录中的 AES-256-GCM 加密原始文件（文件名、密文哈希、类型、大小、加密版本）。
- **写入时机**：仅在复核确认时写入——若导入任务带加密原文件，则建立报告与密文文件的关联，并回写 `medical_report.report_file_id`。
- **删除**：随报告级联删除；删成员/恢复备份前会先收集密文路径做磁盘清理。

### 8. examination_result — 正式检测结果

- **作用**：家庭健康数据的最终事实：项目名（原始名 + 字典 ID）、结果值/文本、单位、参考范围、异常状态（high/low/abnormal/normal/unknown）、检测方法、检测日期。趋势统计、异常列表、健康档案全部读这张表。
- **写入时机**：**铁律——只能由「复核确认」流程写入**。`confirm_candidate` 时，把候选表中所有 `confirmed = 1` 的项目批量转入（`flush_confirmed_items`），写入即 `review_status = 'confirmed'`。
- **更新时机**：目前仅一处：报告编辑时同步 `test_date`。单条结果的手工修正尚未实现（待确认需求）。
- **删除**：随报告或成员级联删除。

### 9. report_import_job — 导入任务

- **作用**：一次文件导入的全过程记录：来源文件名/类型、状态机（running → needs_review / failed / succeeded）、进度、识别引擎、错误信息、关联的候选 ID 与报告 ID、加密文件路径、原始文本、来源哈希。也是「导入记录」页的数据源。
- **写入时机**：
  - 导入开始即创建（状态 running、进度 5%）；
  - 解析/OCR 失败 → 置 failed 并记录错误；成功 → 置 needs_review 并回填引擎、候选 ID、全文文本；确认成功 → 置 succeeded 并回填报告 ID。
- **删除**：导入记录页删除任务（未确认的候选数据与密文文件一并清理）；丢弃候选时也会删除任务。已确认的任务只删记录，不动正式报告。

### 10. report_candidate — OCR 候选报告头

- **作用**：识别出的报告草稿头：报告名、医院、类型、检查日期、页数、引擎、状态（reviewing → confirmed）、识别原文。
- **写入时机**：导入流程在解析完成后创建（状态 reviewing），报告名 = 文件名 +（用户选择的类型）。
- **更新时机**：复核页改报告头（`update_candidate_header`，类型经三类归一化校验）。
- **删除**：确认后状态置 confirmed（保留）；丢弃则直接物理删除候选及全部项目（不保留 discarded 记录）；删除未完成的导入任务时级联删除。

### 11. report_candidate_item — OCR 候选检测项目

- **作用**：识别出的逐条项目草稿：项目名/代号、结果、单位、参考范围、异常状态、置信度、`edited`（人工改过）、`confirmed`（人工确认）、序号与页码。
- **写入时机**：
  - 导入时随候选头批量写入解析结果；
  - 复核页手动补录项目（`add_candidate_item`，写入即确认）。
- **更新时机**：复核页编辑项目（`update_candidate_item`）——重算异常状态、按报告名+类型重新匹配字典标准 ID，置 `edited = 1`；勾选/取消确认。
- **删除**：复核页逐条删除；随候选/任务级联删除。

### 12. health_reminder — 健康提醒

- **作用**：按成员（可空 = 通用）记录复检等提醒：标题、日期、内容、状态。
- **写入时机**：统计页「新建提醒」（`create_reminder`）。**没有编辑功能**，只有创建与删除（`delete_reminder`）。成员删除时级联清理。

### 13. backup_record — 备份记录

- **作用**：每次备份的台账：文件名/路径、大小、SHA-256、是否含密文文件、报告数/文件数、状态。
- **写入时机**：用户在备份页执行「创建备份」成功后写入一条（备份本体是 `VACUUM INTO` 生成的 SQLCipher 密文快照）。校验、恢复为只读操作，不写此表。

## 五、核心数据流：一份报告的生命周期

```
选择文件导入
  │  ① 哈希去重检查（同成员 + 同文件哈希 → 直接跳过）
  │  ② 原始文件 AES-256-GCM 加密落盘（vault 目录，磁盘不留明文）
  │
  ├─ 写 report_import_job          （创建任务，running）
  ├─ PDF 分流解析 / OCR → 解析器
  ├─ 写 report_candidate           （创建候选头，reviewing）
  ├─ 写 report_candidate_item      （批量写入识别项目）
  └─ 改 report_import_job          （needs_review，回填引擎/文本）
        │
用户在复核页核对修正
  ├─ 改 report_candidate / report_candidate_item（编辑即 edited=1、重算异常、匹配字典）
        │
点「全部确认并保存」  ←──── 唯一正式数据入口
  ├─ 候选项目全部置 confirmed
  ├─ 写 medical_report             （completed + confirmed）
  ├─ 写 report_file                （关联密文原文件）
  ├─ 写 examination_result         （仅 confirmed=1 的项目转入）
  ├─ 改 report_candidate           （状态 confirmed）
  └─ 改 report_import_job          （succeeded，回填报告 ID）
        │
之后：详情页编辑报告 / 导出明细 / 趋势统计（读 examination_result）
```

**丢弃路径**：复核前丢弃 → 物理删除候选 + 项目 + 任务记录 + 密文文件，不留任何痕迹；确认后不可丢弃。

## 六、写入时机速查表

| 触发场景 | 涉及表的写入 |
|----------|--------------|
| 首次启动初始化数据库 | schema_migrations、system_config、examination_category、examination_item |
| 程序升级（V1→V3） | schema_migrations、examination_item（V2 补字典）、medical_report/report_candidate 类型归一化（V3） |
| 添加/编辑/删除成员 | family_member |
| 导入报告文件 | report_import_job、report_candidate、report_candidate_item |
| 复核页编辑/补录/勾选 | report_candidate、report_candidate_item |
| 复核确认保存 | medical_report、report_file、examination_result、report_candidate（状态）、report_candidate_item（确认标记）、report_import_job（状态） |
| 丢弃候选 / 删除导入记录 | report_candidate、report_candidate_item、report_import_job（物理删除） |
| 编辑正式报告 | medical_report、examination_result.test_date 同步 |
| 删除正式报告 | medical_report、examination_result、report_file（级联）+ 密文文件清理 |
| 新建/删除提醒 | health_reminder |
| 修改设置 | system_config |
| 执行备份 | backup_record |

## 七、维护提示

1. **改动正式结果数据的唯一合法通道是复核确认流程**；未来若实现「正式结果单条修正」，需在 `examination_result` 上新增受控更新命令并记录 `updated_at`。
2. **新增字典项目**应走新版本迁移（V4+）播种，禁止运行期写 `examination_item`，避免备份恢复后字典不一致。
3. **删除成员前必须先处置报告**：外键 RESTRICT 保证不会静默丢报告，前端需引导用户先删报告再删成员。
4. `schema_migrations` 版本高于程序时应用会拒绝启动，属于防降级保护，属正常现象。
