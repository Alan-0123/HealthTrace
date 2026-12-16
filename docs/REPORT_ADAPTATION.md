# 新增检验报告单适配指南

> 目标：后续遇到新的医院/新报告的 PDF、图片时，**优先用“字典 + 常量配置”解决，不改解析流程**；
> 只有出现全新的版式结构（不是文字/标点差异）时才改解析代码。

## 一、整体链路与扩展边界

```
PDF/图片
  └─ pdfplumber sidecar（列感知提取文本）           tools/pdf_sidecar/extract_pdf.py
       └─ normalize_pdf_text（PDF 专用：中英文补空格、折行拼接）   services/pdf_service.rs
            └─ parse_report → parse_single_line（归一化/过滤/分词/取值/判定） services/parser.rs
                 └─ add_item → match_item（名称/代号 → 字典 ID）   database/repository/{candidate,dictionary}.rs
                      └─ 候选表（待人工复核）→ 确认后写正式结果
```

解析层只做“把一行表格文字变成结构化字段”，不针对某一家医院写死逻辑。
可扩展点全部收口在**常量表 + 字典数据 + 通用规则**里：

| 扩展点 | 位置 | 作用 | 新增报告单时何时改 |
|---|---|---|---|
| 字典项目 | `examination_item`（界面维护 / 字典导入 / 迁移播种） | 标准名、缩写、别名、单位、默认参考范围 | **几乎每次都要补新项目**，但属于数据配置，不改代码 |
| 噪声行标记 | `parser.rs` `NOISE_MARKERS` | 命中即忽略整行（页脚免责、互认说明等固定话术） | 报告多出新的固定脚注话术时追加一行 |
| 单位表 | `parser.rs` `UNIT_ALIASES` | 完整 token 匹配单位（含别名/规范写法） | 出现全新单位写法时追加一行 |
| 报告类型关键词 | `parser.rs` `REPORT_TYPE_RULES` | 推断报告细分类型；命中多个类型时不推断 | 新细分类型关键词时追加一行（可选） |
| 分层目标值 | `parser.rs` `TIER_GROUP_PATTERN` | 识别“健康人群/中高危… 宜<数值”分层参考并合并续行 | 新人群分层叫法时追加 |
| 括号注释/标记 | `parser.rs` `clean_name_token` / `strip_leading_marks` | 通用剥除 `(9-HR)`、`（免费）`、`(高倍视野)` 等括号注释与前导 `*`；括号内是代号（`(ALT)`）则回填为代号 | **通常不用改** |
| 代号字符集 | `parser.rs` `is_code_token` | 允许字母数字/希腊字母/`# % - . ' _ + ( ) /`；`Ca(校正)` 这类“字母+中文括号”由 `is_code_token_with_cjk_qualifier` 识别 | **通常不用改** |
| 结果与箭头 | `parser.rs` `is_result_token` / `strip_result_arrow` | 贴结果箭头（`3.90↓`）、前置箭头（`↓ 3.90`）均识别，结果文本不含箭头 | **通常不用改** |
| 名称匹配归一化 | `dictionary.rs` `match_key_variants` | 名称依次尝试原文 / 去 `*` 标记 / 去全部括号注释并去空白；代号按原文匹配 | **通常不用改** |

## 二、新增报告单的最小适配步骤

### 1. 先导入试一次，看解析结果（0 代码）

导入后在复核页看三样：
- 报告头：医院、检查时间、报告名称是否正确；
- 每行候选：项目名、代号、结果、单位、参考范围；
- 是否出现「未匹配」或莫名多出的行（如页脚文字）。

### 2. 补字典（最常见，无需改代码）

在「检查字典」逐个新增，或走字典导入（JSON/CSV）。内置迁移 `v11` 已补齐常见生化组合项目，
后续如再遇到缺项，优先用字典维护/字典导入，避免为一个项目发版。

新增字典项时：
- **标准名**：用通用规范叫法（如 `谷氨酰转肽酶`、`非高密度脂蛋白胆固醇`）；
- **缩写**：报告上“代号”列的原样写法（如 `A/G`、`Ca(校正)`、`非HDL-C`），匹配不区分大小写；
- **别名**：其他医院可能出现的完整叫法，英文逗号分隔、不写空格（如 `白球比,白球比例,A/G`）；
- 括号注释（`(9-HR)`、`（免费）`）会被解析层剥掉，**不需要写进别名**；
- 单位、默认参考范围：字典里的值会在候选未识别到单位/参考时自动回填。

字典 JSON 导入示例（完整分类树可用界面「导出 → JSON」拿到，项目按下面结构加即可）：

```json
{
  "version": 1,
  "exportedAt": "",
  "categories": [
    {
      "id": "cat_electrolyte",
      "name": "电解质",
      "sortOrder": 70,
      "level": 1,
      "children": [],
      "items": [
        {
          "id": "item_AG",
          "standardName": "阴离子间隙",
          "englishName": null,
          "abbreviation": "AG",
          "aliases": ["阴离子间隙", "AG"],
          "defaultUnit": "mmol/L",
          "defaultReferenceText": "8-16",
          "defaultReferenceMin": 8,
          "defaultReferenceMax": 16,
          "resultType": "numeric",
          "description": null,
          "sortOrder": 760
        }
      ]
    }
  ]
}
```

### 3. 有噪声行 → 往 `NOISE_MARKERS` 追加一行

例如新报告页脚出现“本报告仅对本次检测负责”，就在 `parser.rs` 的 `NOISE_MARKERS` 加 `"仅对本次检测负责"`。
只追加固定话术片段，不要写正则或整段长句。

### 4. 有陌生单位 → 往 `UNIT_ALIASES` 追加一行

格式：`("规范写法", &["规范写法", "别名1"])`。单位按**完整 token** 识别，不再用子串匹配，
因此不会出现 `s` 命中 `mOsm/L`/`cysc` 的问题；紧贴范围/结果的单位（`12--88pg/mL`、`75.3%`）会自动剥离前缀再识别。

### 5. 全新的版式 / 特殊规则 → 才改解析或 sidecar

只有当出现以下情况才需要改代码：
- 表格不是“代号 名称 结果 参考范围”的行式文本（如多列并排且 sidecar 读序错误）→ 改 `tools/pdf_sidecar/extract_pdf.py`（改完必须重建 exe：`python tools/pdf_sidecar/build_sidecar.py`）；
- 出现新的结构化参考描述（不是普通上下限、也不是“人群 + 宜<”分层）→ 在 `parser.rs` 增加识别分支；
- 出现新的“结果形态”（如比值文字结果、范围结果 `3.5–5.0` 这类）→ 在 `is_result_token` / 判定层扩展。

### 6. 固化回归（强烈建议）

1. 用 sidecar 把新报告的脱敏文本存为 `tests/fixtures/xxxx_pdfplumber.txt`（多页用 `\n<<<PAGE>>>\n` 分隔）；
2. 在 `src-tauri/tests/report_panel_regression.rs` 里仿照 `biochem_panel_fixture_parses_and_matches_completely` 断言：项数、关键字段、异常项、字典命中数；
3. 跑全量测试：
   ```bash
   cd src-tauri
   NO_PROXY="*" no_proxy="*" cargo test
   ```
   已有血常规 26 项、尿常规 25 项、流式 8 项、NK 12 项、细胞因子 12 项、PTH 1 项与本次组合生化 32 项回归用例。

## 三、本次 11111.pdf 修复后预期输出

- 报告头：`河南省人民医院` / `2026-12-12 08:18:00` / 多组合报告不再误填 `血脂`，报告名仅取文件名 `11111`；
- 32 个候选项目：无页脚垃圾项，`*` 与 `(9-HR)`/`（免费）` 已清理，15 项带 `(9-HR)` 的结果恢复真实数值；
- `A/G 白球比 1.8 1.2--2.3`、`AG 阴离子间隙 3.90↓ 8--16`、`Ca(校正) 校正钙 2.31` 正常成项；
- `非HDL-C 非高密度脂蛋白胆固醇 2.829` 独立成项，不再误配到 `高密度脂蛋白胆固醇`；
- LDL-C / 非HDL-C 的 `reference_text` 保留四层分层目标值，`reference_min/max` 为空，判定为未判定；
- 单位：`mg/l → mg/L`、`mOsm/L`、`ml/min`（eGFR 由字典默认单位回填）；
- 字典补齐后 32/32 匹配；异常 5 项：氯 112.2 偏高、肌酐 105.4 偏高、胱抑素C 1.138 偏高、阴离子间隙 3.90 偏低、eGFR 75.93 偏低；LDL-C、非HDL-C、校正钙为未判定，其余 24 项正常。

## 四、刻意保持不变的约束

- PDF 有文字层就只走文字解析、不回退 OCR（`pdf_service::pdf_route`）；
- 匹配仍是“整段精确比对”（标准名/缩写不区分大小写/别名整段），**不做模糊包含匹配**，防止把相近指标错误合并趋势；
- 候选数据与正式结果依然物理隔离，任何解析/匹配改善都不会直接改动已确认的正式结果；
- 勾选「确认」不再置 `edited = 1`，保证补字典/改字典后未匹配行仍能自动重匹配。
