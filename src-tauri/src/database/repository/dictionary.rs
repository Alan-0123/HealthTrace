//! 检测项目字典仓储层。
//!
//! 字典为公共参考数据：运行期允许受控维护（新增/编辑/删除），
//! 但删除正式结果仍在引用的项目会被拒绝，避免破坏趋势聚合口径。

use crate::errors::{AppError, AppResult};
use crate::models::{
    ExamCategory, ExamCategoryInput, ExamCategoryUpdate, ExamItem, ExamItemInput, ExamItemPatch,
};
use crate::utils;
use rusqlite::{params, Connection, OptionalExtension};

const RESULT_TYPES: [&str; 2] = ["numeric", "qualitative"];

/// 关键词 → 预置子分类名。只作为“分类名直接命中”失败后的兜底，
/// 返回值仍需到数据库查 ID，因此新增/改名的分类同样可用。
const KEYWORD_CATEGORY_NAMES: &[(&str, &str)] = &[
    ("血常规", "血常规"),
    ("尿常规", "尿常规"),
    ("肝功能", "肝功能"),
    ("肾功能", "肾功能"),
    ("血脂", "血脂"),
    ("血糖", "血糖"),
    ("电解质", "电解质"),
    ("心电图", "心电图"),
    ("ecg", "心电图"),
    ("ekg", "心电图"),
    ("功能检查", "心电图"),
    ("波形图类报告", "心电图"),
    ("病理", "病理检查"),
    ("免疫组化", "病理检查"),
    ("镜下", "病理检查"),
    ("医学影像", "影像检查"),
    ("图文描述类报告", "影像检查"),
    ("影像", "影像检查"),
    ("ct", "影像检查"),
    ("mri", "影像检查"),
    ("超声", "影像检查"),
    ("b超", "影像检查"),
    ("彩超", "影像检查"),
];

/// 关键词包含判断：短的纯 ASCII 词按 token 边界匹配，避免 "ct" 命中 "object"。
fn text_contains(text_lower: &str, needle: &str) -> bool {
    if needle.chars().all(|c| c.is_ascii_alphanumeric()) && needle.len() <= 4 {
        text_lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|token| token == needle)
    } else {
        text_lower.contains(needle)
    }
}

/// 由报告名称/类型推导候选分类 ID，用于在同代号跨类型场景下优先匹配本类项目。
///
/// 动态规则：① 数据库里任意**子分类**名称出现在文本中即命中（取最长名称，兼容新增子类）；
/// ② 否则用关键词别名映射到预置分类名，再回库查 ID；③ 大分类不参与提示。
pub fn category_hint_for_text(conn: &Connection, text: &str) -> AppResult<Option<String>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let lower = text.to_lowercase();
    let cats = categories(conn)?;
    let is_sub = |c: &ExamCategory| {
        c.parent_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .is_some()
    };

    // 1) 子分类名直接命中；长名称优先，避免被短名称抢走。
    let mut best: Option<(usize, String)> = None;
    for c in cats.iter().filter(|c| is_sub(c)) {
        let name = c.name.trim();
        if name.is_empty() {
            continue;
        }
        let hit = if name.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            text_contains(&lower, &name.to_lowercase())
        } else {
            text.contains(name)
        };
        if hit {
            let len = name.chars().count();
            if best.as_ref().map_or(true, |(prev, _)| len > *prev) {
                best = Some((len, c.id.clone()));
            }
        }
    }
    if let Some((_, id)) = best {
        return Ok(Some(id));
    }

    // 2) 关键词别名 → 动态查库，旧版硬编码 ID 不再需要。
    for (keyword, category_name) in KEYWORD_CATEGORY_NAMES {
        if !text_contains(&lower, keyword) {
            continue;
        }
        if let Some(c) = cats
            .iter()
            .find(|c| is_sub(c) && c.name.trim() == *category_name)
        {
            return Ok(Some(c.id.clone()));
        }
    }
    Ok(None)
}

pub fn categories(conn: &Connection) -> AppResult<Vec<ExamCategory>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.name, c.parent_id, c.sort_order,
                (SELECT COUNT(*) FROM examination_item i WHERE i.category_id = c.id)
         FROM examination_category c
         LEFT JOIN examination_category p ON p.id = c.parent_id
         ORDER BY COALESCE(p.sort_order, c.sort_order) ASC, c.sort_order ASC, c.name ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(ExamCategory {
            id: row.get(0)?,
            name: row.get(1)?,
            parent_id: row.get(2)?,
            sort_order: row.get(3)?,
            item_count: row.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn items(conn: &Connection, category_id: Option<&str>) -> AppResult<Vec<ExamItem>> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.category_id, c.name, i.standard_name, i.english_name, i.abbreviation,
                i.aliases, i.default_unit, i.default_reference_text, i.default_reference_min,
                i.default_reference_max, i.result_type, i.description, i.sort_order
         FROM examination_item i
         JOIN examination_category c ON c.id = i.category_id
         LEFT JOIN examination_category p ON p.id = c.parent_id
         WHERE (?1 IS NULL OR i.category_id = ?1)
         ORDER BY COALESCE(p.sort_order, c.sort_order) ASC, c.sort_order ASC,
                  i.sort_order ASC, i.standard_name ASC",
    )?;
    let rows = stmt.query_map(params![category_id], |row| map_exam_item(row))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn map_exam_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExamItem> {
    let aliases: Option<String> = row.get(6)?;
    Ok(ExamItem {
        id: row.get(0)?,
        category_id: row.get(1)?,
        category_name: row.get(2)?,
        standard_name: row.get(3)?,
        english_name: row.get(4)?,
        abbreviation: row.get(5)?,
        aliases: aliases
            .map(|a| {
                a.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        default_unit: row.get(7)?,
        default_reference_text: row.get(8)?,
        default_reference_min: row.get(9)?,
        default_reference_max: row.get(10)?,
        result_type: row.get(11)?,
        description: row.get(12)?,
        sort_order: row.get(13)?,
    })
}

/// 名称匹配变体：原文、去前导标记（`*`/`☆`）、去全部括号注释并去空白。
/// 用于兜底“报告原文与字典写法仅差标记/括号说明/空格”的情况，避免为每个微调都加别名。
fn match_key_variants(raw: &str) -> Vec<String> {
    let base = raw.trim();
    let mut out: Vec<String> = Vec::new();
    let mut push = |value: String| {
        let value = value.trim().to_string();
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    };
    push(base.to_string());
    let unmarked = base
        .trim_start_matches(|c: char| matches!(c, '*' | '☆' | '★'))
        .to_string();
    push(unmarked.clone());
    let mut cleaned = String::new();
    let mut depth = 0i32;
    for ch in unmarked.chars() {
        match ch {
            '(' | '（' => depth += 1,
            ')' | '）' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            _ => {
                if depth == 0 && !ch.is_whitespace() {
                    cleaned.push(ch);
                }
            }
        }
    }
    push(cleaned);
    out
}

/// 依据项目名称或缩写匹配标准项目 ID。
///
/// 匹配顺序：先在 `category_hint` 指定的分类内按 名称 → 缩写 → 同义词 查找；
/// 若未命中再在全局范围内查找。这样可在血常规与尿常规共用 WBC/RBC 等代号时，
/// 依据报告类型正确归属到对应项目，避免跨类型错误合并趋势。
/// 名称会尝试“原文 / 去标记 / 去括号注释去空白”三种写法；代号只按原文匹配（避免 Ca(校正) 被降级成 Ca）。
pub fn match_item(
    conn: &Connection,
    name: &str,
    code: Option<&str>,
    category_hint: Option<&str>,
) -> AppResult<Option<String>> {
    let name = name.trim();
    let code = code.map(|c| c.trim()).filter(|c| !c.is_empty());
    let mut candidates: Vec<String> = Vec::new();
    for variant in match_key_variants(name) {
        if !candidates.contains(&variant) {
            candidates.push(variant);
        }
    }
    if let Some(code) = code {
        if !candidates.iter().any(|v| v == code) {
            candidates.push(code.to_string());
        }
    }

    let scopes: Vec<Option<&str>> = match category_hint {
        Some(hint) => vec![Some(hint), None],
        None => vec![None],
    };

    for scope in scopes {
        for cand in &candidates {
            if cand.is_empty() {
                continue;
            }
            let found = match scope {
                Some(cat) => conn
                    .query_row(
                        "SELECT id FROM examination_item
                         WHERE category_id = ?2
                           AND (abbreviation = ?1 COLLATE NOCASE
                                OR standard_name = ?1
                                OR (',' || COALESCE(aliases, '') || ',') LIKE '%,' || ?1 || ',%')
                         LIMIT 1",
                        params![cand.as_str(), cat],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?,
                None => conn
                    .query_row(
                        "SELECT id FROM examination_item
                         WHERE abbreviation = ?1 COLLATE NOCASE
                            OR standard_name = ?1
                            OR (',' || COALESCE(aliases, '') || ',') LIKE '%,' || ?1 || ',%'
                         LIMIT 1",
                        [cand.as_str()],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?,
            };
            if found.is_some() {
                return Ok(found);
            }
        }
    }
    Ok(None)
}

pub fn item_name(conn: &Connection, item_id: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT standard_name FROM examination_item WHERE id = ?1",
            [item_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?)
}

/* ------------------------------- 字典维护（新增/编辑/删除） ------------------------------- */

fn clean_aliases(aliases: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for alias in aliases {
        let trimmed = alias.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_string()) {
            continue;
        }
        out.push(trimmed.to_string());
    }
    out
}

fn validate_result_type(result_type: &str) -> AppResult<()> {
    if RESULT_TYPES.contains(&result_type) {
        Ok(())
    } else {
        Err(AppError::validation("结果类型只允许：numeric（数值）、qualitative（定性）。"))
    }
}

/// 校验分类存在并返回其名称。
fn category_exists(conn: &Connection, category_id: &str) -> AppResult<()> {
    let found: Option<String> = conn
        .query_row(
            "SELECT name FROM examination_category WHERE id = ?1",
            [category_id],
            |row| row.get(0),
        )
        .optional()?;
    if found.is_none() {
        return Err(AppError::not_found("指定的字典分类不存在。"));
    }
    Ok(())
}

/// 标准名全局唯一校验（排除指定项目自身；别名/缩写允许跨分类重名，如血/尿常规的 WBC）。
fn ensure_standard_name_available(
    conn: &Connection,
    standard_name: &str,
    exclude_item_id: Option<&str>,
) -> AppResult<()> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM examination_item WHERE standard_name = ?1 LIMIT 1",
            [standard_name],
            |row| row.get(0),
        )
        .optional()?;
    let conflict = match (&existing, exclude_item_id) {
        (Some(id), Some(exclude)) => id != exclude,
        (Some(_), None) => true,
        (None, _) => false,
    };
    if conflict {
        return Err(AppError::conflict(format!(
            "字典中已存在标准名为「{standard_name}」的项目，请直接选用或先删除原项目。"
        )));
    }
    Ok(())
}

/// 单条字典项目完整查询（含分类名）。
pub fn get_item(conn: &Connection, item_id: &str) -> AppResult<ExamItem> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.category_id, c.name, i.standard_name, i.english_name, i.abbreviation,
                i.aliases, i.default_unit, i.default_reference_text, i.default_reference_min,
                i.default_reference_max, i.result_type, i.description, i.sort_order
         FROM examination_item i
         JOIN examination_category c ON c.id = i.category_id
         WHERE i.id = ?1",
    )?;
    let mut rows = stmt.query_map([item_id], |row| map_exam_item(row))?;
    rows.next()
        .transpose()?
        .ok_or_else(|| AppError::not_found("字典项目不存在或已被删除。"))
}

/// 未显式指定排序号时，在同分类末尾追加，步长为 10。
fn next_item_sort_order(conn: &Connection, category_id: &str) -> AppResult<i64> {
    let max: Option<i64> = conn
        .query_row(
            "SELECT MAX(sort_order) FROM examination_item WHERE category_id = ?1",
            [category_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(max.unwrap_or(0) + 10)
}

/// 新增字典项目。标准名全局唯一；别名与缩写允许与既有项目重复。
pub fn create_item(conn: &Connection, input: &ExamItemInput) -> AppResult<ExamItem> {
    let standard_name = input.standard_name.trim().to_string();
    if standard_name.is_empty() {
        return Err(AppError::validation("标准项目名称不能为空。"));
    }
    let category_id = input.category_id.trim().to_string();
    if category_id.is_empty() {
        return Err(AppError::validation("请选择所属分类。"));
    }
    category_exists(conn, &category_id)?;

    let result_type = input
        .result_type
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("numeric")
        .to_string();
    validate_result_type(&result_type)?;
    ensure_standard_name_available(conn, &standard_name, None)?;

    let id = format!("item_{}", utils::new_id());
    let aliases = clean_aliases(&input.aliases).join(",");
    let sort_order = match input.sort_order {
        Some(value) => value,
        None => next_item_sort_order(conn, &category_id)?,
    };
    conn.execute(
        "INSERT INTO examination_item
         (id, category_id, standard_name, english_name, abbreviation, aliases,
          default_unit, default_reference_text, default_reference_min, default_reference_max,
          result_type, description, sort_order, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            id,
            category_id,
            standard_name,
            input.english_name.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            input.abbreviation.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            aliases,
            input.default_unit.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            input.default_reference_text.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            input.default_reference_min,
            input.default_reference_max,
            result_type,
            input.description.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            sort_order,
            utils::now_ms()
        ],
    )?;
    get_item(conn, &id)
}

/// 编辑字典项目。None = 不修改；文本传空串 = 清空；aliases 传数组整体替换。
pub fn update_item(conn: &Connection, item_id: &str, patch: &ExamItemPatch) -> AppResult<ExamItem> {
    let current = get_item(conn, item_id)?;

    let category_id = patch
        .category_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(&current.category_id)
        .to_string();
    if category_id != current.category_id {
        category_exists(conn, &category_id)?;
    }

    let standard_name = patch
        .standard_name
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(&current.standard_name)
        .to_string();
    if standard_name != current.standard_name {
        ensure_standard_name_available(conn, &standard_name, Some(item_id))?;
    }

    let result_type = patch
        .result_type
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(&current.result_type)
        .to_string();
    validate_result_type(&result_type)?;

    let clear = |patched: &Option<String>, current_value: &Option<String>| -> Option<String> {
        match patched {
            None => current_value.clone(),
            Some(v) => {
                let trimmed = v.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
        }
    };
    let aliases = match &patch.aliases {
        None => current.aliases.clone(),
        Some(list) => clean_aliases(list),
    };
    let reference_text = clear(&patch.default_reference_text, &current.default_reference_text);
    let reference_min = patch.default_reference_min.or(current.default_reference_min);
    let reference_max = patch.default_reference_max.or(current.default_reference_max);
    let sort_order = match patch.sort_order {
        Some(value) => value,
        None if category_id != current.category_id => next_item_sort_order(conn, &category_id)?,
        None => current.sort_order,
    };

    conn.execute(
        "UPDATE examination_item SET
            category_id = ?1,
            standard_name = ?2,
            english_name = ?3,
            abbreviation = ?4,
            aliases = ?5,
            default_unit = ?6,
            default_reference_text = ?7,
            default_reference_min = ?8,
            default_reference_max = ?9,
            result_type = ?10,
            description = ?11,
            sort_order = ?12
         WHERE id = ?13",
        params![
            category_id,
            standard_name,
            clear(&patch.english_name, &current.english_name),
            clear(&patch.abbreviation, &current.abbreviation),
            aliases.join(","),
            clear(&patch.default_unit, &current.default_unit),
            reference_text,
            reference_min,
            reference_max,
            result_type,
            clear(&patch.description, &current.description),
            sort_order,
            item_id
        ],
    )?;
    let updated = get_item(conn, item_id)?;
    sync_linked_results(conn, item_id, &current, &updated)?;
    Ok(updated)
}

/// 字典项目变更后，同步更新已确认的正式结果中与字典定义关联的字段。
///
/// 仅同步本次实际发生变化的字段，避免覆盖历史数据中未受影响的识别值。
/// 参考范围变化时同时重算异常判定，保证趋势统计与异常清单口径一致。
fn sync_linked_results(
    conn: &Connection,
    item_id: &str,
    old: &ExamItem,
    new: &ExamItem,
) -> AppResult<()> {
    let unit_changed = old.default_unit != new.default_unit;
    let ref_changed = old.default_reference_text != new.default_reference_text
        || old.default_reference_min != new.default_reference_min
        || old.default_reference_max != new.default_reference_max;
    if !unit_changed && !ref_changed {
        return Ok(());
    }

    let rows: Vec<(String, Option<f64>, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, result_value, result_text FROM examination_result WHERE item_id = ?1",
        )?;
        let mapped = stmt.query_map([item_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<f64>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut collected = Vec::new();
        for row in mapped {
            collected.push(row?);
        }
        collected
    };
    if rows.is_empty() {
        return Ok(());
    }

    let now = utils::now_ms();
    for (result_id, result_value, result_text) in rows {
        if unit_changed && !ref_changed {
            conn.execute(
                "UPDATE examination_result SET unit = ?1, updated_at = ?2 WHERE id = ?3",
                params![new.default_unit, now, result_id],
            )?;
        } else if ref_changed {
            let status = utils::classify_abnormal(
                result_value,
                new.default_reference_min,
                new.default_reference_max,
                &result_text,
            );
            if unit_changed {
                conn.execute(
                    "UPDATE examination_result SET unit = ?1, reference_min = ?2,
                        reference_max = ?3, reference_text = ?4, abnormal_status = ?5,
                        updated_at = ?6 WHERE id = ?7",
                    params![
                        new.default_unit,
                        new.default_reference_min,
                        new.default_reference_max,
                        new.default_reference_text,
                        status,
                        now,
                        result_id
                    ],
                )?;
            } else {
                conn.execute(
                    "UPDATE examination_result SET reference_min = ?1, reference_max = ?2,
                        reference_text = ?3, abnormal_status = ?4, updated_at = ?5 WHERE id = ?6",
                    params![
                        new.default_reference_min,
                        new.default_reference_max,
                        new.default_reference_text,
                        status,
                        now,
                        result_id
                    ],
                )?;
            }
        }
    }
    Ok(())
}

/// 导入专用：按原始 ID 插入或更新分类（保留 ID 以维持项目外键引用）。
/// 分类改名走直接 SQL；项目定义的联动由调用方对项目单独处理。
pub fn upsert_category_preserving_id(
    conn: &Connection,
    id: &str,
    name: &str,
    parent_id: Option<&str>,
    sort_order: i64,
) -> AppResult<()> {
    let id = id.trim();
    let name = name.trim();
    if id.is_empty() || name.is_empty() {
        return Err(AppError::validation("导入的分类 ID 与名称不能为空。"));
    }
    // 名称全局唯一：若被其他分类占用则拒绝，避免静默覆盖。
    if let Some(owner) = conn
        .query_row(
            "SELECT id FROM examination_category WHERE name = ?1 AND id != ?2 LIMIT 1",
            params![name, id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        return Err(AppError::conflict(format!(
            "分类名「{name}」已被 {owner} 占用。"
        )));
    }
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM examination_category WHERE id = ?1)",
        params![id],
        |row| row.get::<_, i64>(0),
    )? == 1;
    if exists {
        conn.execute(
            "UPDATE examination_category SET name = ?1, parent_id = ?2, sort_order = ?3
             WHERE id = ?4",
            params![name, parent_id, sort_order, id],
        )?;
    } else {
        conn.execute(
            "INSERT INTO examination_category (id, name, parent_id, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, name, parent_id, sort_order, utils::now_ms()],
        )?;
    }
    Ok(())
}

/// 导入专用：按原始 ID 插入新项目（保留 ID 以维持候选/正式结果引用）。
pub fn insert_item_preserving_id(
    conn: &Connection,
    input: &ExamItemInput,
    id: &str,
) -> AppResult<()> {
    let id = id.trim();
    if id.is_empty() {
        return Err(AppError::validation("导入的项目 ID 不能为空。"));
    }
    let standard_name = input.standard_name.trim();
    if standard_name.is_empty() {
        return Err(AppError::validation("导入的项目标准名不能为空。"));
    }
    let category_id = input.category_id.trim();
    category_exists(conn, category_id)?;
    let result_type = input
        .result_type
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("numeric");
    validate_result_type(result_type)?;
    ensure_standard_name_available(conn, standard_name, None)?;
    let sort_order = match input.sort_order {
        Some(value) => value,
        None => next_item_sort_order(conn, category_id)?,
    };
    conn.execute(
        "INSERT INTO examination_item
         (id, category_id, standard_name, english_name, abbreviation, aliases,
          default_unit, default_reference_text, default_reference_min, default_reference_max,
          result_type, description, sort_order, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            id,
            category_id,
            standard_name,
            input.english_name.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            input.abbreviation.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            clean_aliases(&input.aliases).join(","),
            input.default_unit.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            input.default_reference_text.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            input.default_reference_min,
            input.default_reference_max,
            result_type,
            input.description.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            sort_order,
            utils::now_ms()
        ],
    )?;
    Ok(())
}

/// 删除字典项目。
///
/// 正式结果仍在引用时拒绝（保护趋势统计口径）；
/// 仅候选草稿引用时先解除引用再删除。
pub fn delete_item(conn: &Connection, item_id: &str) -> AppResult<()> {
    get_item(conn, item_id)?;
    let referenced: i64 = conn.query_row(
        "SELECT COUNT(*) FROM examination_result WHERE item_id = ?1",
        [item_id],
        |row| row.get(0),
    )?;
    if referenced > 0 {
        return Err(AppError::conflict(format!(
            "已有 {referenced} 条正式检测结果引用该项目，删除会破坏历史趋势统计；请保留该项目或先删除相关报告。"
        )));
    }
    conn.execute(
        "UPDATE report_candidate_item SET standard_item_id = NULL WHERE standard_item_id = ?1",
        [item_id],
    )?;
    conn.execute("DELETE FROM examination_item WHERE id = ?1", [item_id])?;
    Ok(())
}

/// 新增字典分类（可作为大分类或子分类）。
pub fn create_category(conn: &Connection, input: &ExamCategoryInput) -> AppResult<ExamCategory> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::validation("分类名称不能为空。"));
    }
    if duplicate_category_name(conn, name, None)? {
        return Err(AppError::conflict(format!("已存在同名分类「{name}」。")));
    }
    let parent_id = input.parent_id.as_deref().map(str::trim).filter(|v| !v.is_empty());
    if let Some(pid) = parent_id {
        category_exists(conn, pid)?;
    }
    let id = format!("cat_{}", utils::new_id());
    conn.execute(
        "INSERT INTO examination_category (id, name, parent_id, sort_order, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id,
            name,
            parent_id,
            input.sort_order.unwrap_or(0),
            utils::now_ms()
        ],
    )?;
    categories(conn)?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| AppError::internal("分类创建后回读失败。"))
}

/// 编辑字典分类：支持改名、调整上级分类与排序。
pub fn update_category(
    conn: &Connection,
    category_id: &str,
    input: &ExamCategoryUpdate,
) -> AppResult<ExamCategory> {
    let trimmed = input.name.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("分类名称不能为空。"));
    }
    let current_order: i64 = conn
        .query_row(
            "SELECT sort_order FROM examination_category WHERE id = ?1",
            [category_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("字典分类不存在或已被删除。"))?;

    if duplicate_category_name(conn, trimmed, Some(category_id))? {
        return Err(AppError::conflict(format!("已存在同名分类「{trimmed}」。")));
    }

    // 编辑分类时前端提交完整表单：parent_id = None 表示移到顶层。
    let parent_id = input
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    if let Some(ref pid) = parent_id {
        if pid == category_id {
            return Err(AppError::validation("分类不能将自身作为上级分类。"));
        }
        category_exists(conn, pid)?;
        if would_create_cycle(conn, category_id, pid)? {
            return Err(AppError::validation("不能将分类移动到自己的子分类下。"));
        }
    }

    let sort_order = input.sort_order.unwrap_or(current_order);
    conn.execute(
        "UPDATE examination_category SET name = ?1, parent_id = ?2, sort_order = ?3 WHERE id = ?4",
        params![trimmed, parent_id, sort_order, category_id],
    )?;
    categories(conn)?
        .into_iter()
        .find(|c| c.id == category_id)
        .ok_or_else(|| AppError::internal("分类更新后回读失败。"))
}

fn duplicate_category_name(
    conn: &Connection,
    name: &str,
    exclude_id: Option<&str>,
) -> AppResult<bool> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM examination_category
             WHERE name = ?1 AND (?2 IS NULL OR id != ?2) LIMIT 1",
            params![name, exclude_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// 检测将 category_id 挂到 new_parent_id 下是否会形成环。
fn would_create_cycle(conn: &Connection, category_id: &str, new_parent_id: &str) -> AppResult<bool> {
    let mut cursor = Some(new_parent_id.to_string());
    let mut visited = std::collections::HashSet::new();
    while let Some(id) = cursor {
        if id == category_id {
            return Ok(true);
        }
        if !visited.insert(id.clone()) {
            return Ok(true);
        }
        cursor = conn
            .query_row(
                "SELECT parent_id FROM examination_category WHERE id = ?1",
                [&id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
    }
    Ok(false)
}

/// 删除字典分类。分类下仍有项目、子分类，或已被报告引用时拒绝。
pub fn delete_category(conn: &Connection, category_id: &str) -> AppResult<()> {
    let report_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM medical_report WHERE category_id = ?1",
        [category_id],
        |row| row.get(0),
    )?;
    if report_count > 0 {
        return Err(AppError::conflict(format!(
            "已有 {report_count} 份报告关联该分类，请先把这些报告改到其他分类。"
        )));
    }
    let item_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM examination_item WHERE category_id = ?1",
        [category_id],
        |row| row.get(0),
    )?;
    if item_count > 0 {
        return Err(AppError::conflict(format!(
            "该分类下还有 {item_count} 个项目，请先删除或转移到其他分类。"
        )));
    }
    let child_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM examination_category WHERE parent_id = ?1",
        [category_id],
        |row| row.get(0),
    )?;
    if child_count > 0 {
        return Err(AppError::conflict(format!(
            "该分类下还有 {child_count} 个子分类，请先删除或转移。"
        )));
    }
    let affected = conn.execute("DELETE FROM examination_category WHERE id = ?1", [category_id])?;
    if affected == 0 {
        return Err(AppError::not_found("字典分类不存在或已被删除。"));
    }
    Ok(())
}

/* --------------------------------- 单元测试 --------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::migrations;
    use crate::models::ExamItemInput;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        migrations::migrate(&conn).expect("migrate");
        conn
    }

    fn input(name: &str, category: &str) -> ExamItemInput {
        ExamItemInput {
            category_id: category.to_string(),
            standard_name: name.to_string(),
            english_name: None,
            abbreviation: Some("TEST".to_string()),
            aliases: vec![" 别名一 ".to_string(), String::new(), "别名一".to_string()],
            default_unit: Some("g/L".to_string()),
            default_reference_text: None,
            default_reference_min: None,
            default_reference_max: None,
            result_type: None,
            description: None,
            sort_order: None,
        }
    }

    #[test]
    fn create_item_assigns_unique_id_and_cleans_aliases() {
        let conn = setup();
        let item = create_item(&conn, &input("超敏C反应蛋白", "cat_cbc")).unwrap();
        assert!(item.id.starts_with("item_"));
        assert_eq!(item.category_name, "血常规");
        assert_eq!(item.aliases, vec!["别名一"]);
        assert_eq!(item.result_type, "numeric");
    }

    #[test]
    fn create_item_rejects_duplicate_standard_name() {
        let conn = setup();
        create_item(&conn, &input("新项目", "cat_other")).unwrap();
        let err = create_item(&conn, &input("新项目", "cat_liver")).unwrap_err();
        assert!(err.message.contains("已存在"));
    }

    #[test]
    fn create_item_rejects_unknown_category() {
        let conn = setup();
        let err = create_item(&conn, &input("新项目", "cat_missing")).unwrap_err();
        assert!(err.message.contains("分类"));
    }

    #[test]
    fn update_item_can_rename_and_clear_fields() {
        let conn = setup();
        let item = create_item(&conn, &input("临时项目", "cat_other")).unwrap();
        let updated = update_item(
            &conn,
            &item.id,
            &ExamItemPatch {
                standard_name: Some("正式项目".to_string()),
                abbreviation: Some(String::new()),
                aliases: Some(vec!["甲".to_string(), "乙".to_string()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.standard_name, "正式项目");
        assert_eq!(updated.abbreviation, None);
        assert_eq!(updated.aliases, vec!["甲", "乙"]);
    }

    #[test]
    fn update_item_rejects_name_taken_by_other() {
        let conn = setup();
        let a = create_item(&conn, &input("项目甲", "cat_other")).unwrap();
        create_item(&conn, &input("项目乙", "cat_other")).unwrap();
        let err = update_item(
            &conn,
            &a.id,
            &ExamItemPatch {
                standard_name: Some("项目乙".to_string()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.message.contains("已存在"));
    }

    #[test]
    fn delete_item_rejected_when_formal_results_reference_it() {
        let conn = setup();
        conn.execute(
            "INSERT INTO family_member (id, name, gender, created_at, updated_at)
             VALUES ('m1', '测试', 'unknown', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO medical_report (id, member_id, report_name, import_status, review_status, created_at, updated_at)
             VALUES ('r1', 'm1', '血常规', 'completed', 'confirmed', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO examination_result
             (id, member_id, report_id, item_id, original_item_name, result_text, abnormal_status, review_status, created_at, updated_at)
             VALUES ('e1', 'm1', 'r1', 'item_WBC', 'WBC', '6.2', 'normal', 'confirmed', 1, 1)",
            [],
        )
        .unwrap();

        let err = delete_item(&conn, "item_WBC").unwrap_err();
        assert!(err.message.contains("正式检测结果引用"));

        // 未被正式结果引用的项目可删除，且候选草稿引用被解除。
        let draft = create_item(&conn, &input("草稿项目", "cat_other")).unwrap();
        conn.execute(
            "INSERT INTO report_candidate (id, member_id, report_name, ocr_engine, status, created_at, updated_at)
             VALUES ('c1', 'm1', '报告', 'test', 'reviewing', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO report_candidate_item
             (id, candidate_id, seq, item_name, result_text, abnormal_status, confidence, edited, confirmed, created_at, updated_at)
             VALUES ('ci1', 'c1', 1, '草稿项目', '1', 'normal', 0, 0, 0, 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE report_candidate_item SET standard_item_id = ?1 WHERE id = 'ci1'",
            params![draft.id],
        )
        .unwrap();
        delete_item(&conn, &draft.id).unwrap();
        let cleared: Option<String> = conn
            .query_row("SELECT standard_item_id FROM report_candidate_item WHERE id = 'ci1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cleared, None);
    }

    #[test]
    fn category_update_and_delete() {
        let conn = setup();
        let renamed = update_category(
            &conn,
            "cat_other",
            &ExamCategoryUpdate {
                name: "特殊检查".to_string(),
                parent_id: None,
                sort_order: None,
            },
        )
        .unwrap();
        assert_eq!(renamed.name, "特殊检查");

        // 分类下有项目时禁止删除。
        let err = delete_category(&conn, "cat_cbc").unwrap_err();
        assert!(err.message.contains("个项目"));

        // 空分类可删除（cat_other 已挂通用项目，改用新建的空分类验证）。
        let empty = create_category(
            &conn,
            &ExamCategoryInput {
                name: "临时空分类".to_string(),
                parent_id: None,
                sort_order: Some(99),
            },
        )
        .unwrap();
        assert!(delete_category(&conn, &empty.id).is_ok());
        let names: Vec<String> = {
            let mut stmt = conn.prepare("SELECT name FROM examination_category ORDER BY sort_order").unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.filter_map(|r| r.ok()).collect()
        };
        assert!(!names.contains(&"临时空分类".to_string()));
        assert!(names.contains(&"特殊检查".to_string()));

        // 分类名重复校验。
        let err = update_category(
            &conn,
            "cat_cbc",
            &ExamCategoryUpdate {
                name: "尿常规".to_string(),
                parent_id: None,
                sort_order: None,
            },
        )
        .unwrap_err();
        assert!(err.message.contains("同名分类"));
    }

    #[test]
    fn delete_category_rejected_when_report_references_it() {
        let conn = setup();
        let category = create_category(
            &conn,
            &ExamCategoryInput {
                name: "报告专用子类".to_string(),
                parent_id: None,
                sort_order: Some(99),
            },
        )
        .unwrap();
        conn.execute(
            "INSERT INTO family_member (id, name, gender, created_at, updated_at)
             VALUES ('m1', '甲', 'unknown', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO medical_report
             (id, member_id, report_name, import_status, review_status, category_id, created_at, updated_at)
             VALUES ('r1', 'm1', '测试报告', 'completed', 'confirmed', ?1, 1, 1)",
            [&category.id],
        )
        .unwrap();

        let err = delete_category(&conn, &category.id).unwrap_err();
        assert!(err.message.contains("报告"), "被报告引用的分类必须禁止删除");
    }

    #[test]
    fn category_hierarchy_create_reparent_and_delete() {
        let conn = setup();
        let big = create_category(
            &conn,
            &ExamCategoryInput {
                name: "gens testing".to_string(),
                parent_id: None,
                sort_order: Some(95),
            },
        )
        .unwrap();
        assert_eq!(big.parent_id, None);

        let sub = create_category(
            &conn,
            &ExamCategoryInput {
                name: "gens subtest".to_string(),
                parent_id: Some(big.id.clone()),
                sort_order: Some(96),
            },
        )
        .unwrap();
        assert_eq!(sub.parent_id.as_deref(), Some(big.id.as_str()));

        // 有子分类时禁止删除大分类。
        let err = delete_category(&conn, &big.id).unwrap_err();
        assert!(err.message.contains("子分类"));

        // 环检测：不能把大分类挂到自己的子分类下。
        let err = update_category(
            &conn,
            &big.id,
            &ExamCategoryUpdate {
                name: big.name.clone(),
                parent_id: Some(sub.id.clone()),
                sort_order: None,
            },
        )
        .unwrap_err();
        assert!(err.message.contains("子分类"));

        // 子分类移出后，大分类可删除。
        update_category(
            &conn,
            &sub.id,
            &ExamCategoryUpdate {
                name: sub.name.clone(),
                parent_id: None,
                sort_order: None,
            },
        )
        .unwrap();
        assert!(delete_category(&conn, &big.id).is_ok());
    }

    #[test]
    fn update_item_syncs_linked_formal_results() {
        let conn = setup();
        conn.execute(
            "INSERT INTO family_member (id, name, gender, created_at, updated_at)
             VALUES ('m1', '测试', 'unknown', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO medical_report (id, member_id, report_name, import_status, review_status, created_at, updated_at)
             VALUES ('r1', 'm1', '肝功能', 'completed', 'confirmed', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO examination_result
             (id, member_id, report_id, item_id, original_item_name, result_value, result_text,
              unit, reference_min, reference_max, reference_text, abnormal_status, review_status, created_at, updated_at)
             VALUES ('e1', 'm1', 'r1', 'item_ALT', 'ALT', '60.0', '60', '旧单位', 0, 40, '0-40', 'high', 'confirmed', 1, 1)",
            [],
        )
        .unwrap();

        // 只改单位：参考范围保持历史识别值，不覆盖。
        update_item(
            &conn,
            "item_ALT",
            &ExamItemPatch {
                default_unit: Some("U/mL".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        let row: (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT unit, reference_text FROM examination_result WHERE id = 'e1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(row.0.as_deref(), Some("U/mL"));
        assert_eq!(row.1.as_deref(), Some("0-40"));

        // 改参考范围：同步字典范围并重算异常判定，同时单位一并带上字典新值。
        update_item(
            &conn,
            "item_ALT",
            &ExamItemPatch {
                default_unit: Some("U/L".to_string()),
                default_reference_text: Some("7-45".to_string()),
                default_reference_min: Some(7.0),
                default_reference_max: Some(45.0),
                ..Default::default()
            },
        )
        .unwrap();
        let row: (Option<String>, Option<String>, Option<f64>, Option<f64>, String) = conn
            .query_row(
                "SELECT unit, reference_text, reference_min, reference_max, abnormal_status
                 FROM examination_result WHERE id = 'e1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(row.0.as_deref(), Some("U/L"));
        assert_eq!(row.1.as_deref(), Some("7-45"));
        assert_eq!(row.2, Some(7.0));
        assert_eq!(row.3, Some(45.0));
        assert_eq!(row.4, "high");
    }

    #[test]
    fn generic_items_seeded_with_reference_and_unit() {
        let conn = setup();
        let img = get_item(&conn, "item_img_exam").unwrap();
        assert_eq!(img.standard_name, "影像检查");
        assert_eq!(img.result_type, "qualitative");

        let alt = get_item(&conn, "item_ALT").unwrap();
        assert_eq!(alt.default_unit.as_deref(), Some("U/L"));
        assert_eq!(alt.default_reference_text.as_deref(), Some("9-50"));
        assert_eq!(alt.default_reference_min, Some(9.0));
        assert_eq!(alt.default_reference_max, Some(50.0));

        let cats = categories(&conn).unwrap();
        assert!(cats.iter().any(|c| c.id == "cat_group_lab" && c.parent_id.is_none()));
        assert!(cats
            .iter()
            .any(|c| c.id == "cat_cbc" && c.parent_id.as_deref() == Some("cat_group_lab")));
    }

    #[test]
    fn match_item_finds_newly_created_item() {
        let conn = setup();
        let item = create_item(&conn, &input("超敏C反应蛋白", "cat_cbc")).unwrap();
        let found = match_item(&conn, "别名一", Some("TEST"), Some("cat_cbc")).unwrap();
        assert_eq!(found.as_deref(), Some(item.id.as_str()));
    }

    #[test]
    fn match_item_accepts_greek_code_and_alias() {
        let conn = setup();
        let mut item_input = input("干扰素α", "cat_cbc");
        item_input.abbreviation = Some("IFN-α".to_string());
        item_input.aliases = vec!["干扰素-α".to_string(), "IFN-α".to_string()];
        let item = create_item(&conn, &item_input).unwrap();
        let found = match_item(&conn, "干扰素α", Some("IFN-α"), None).unwrap();
        assert_eq!(found.as_deref(), Some(item.id.as_str()));
    }

    #[test]
    fn category_hint_matches_custom_subcategory_by_name() {
        let conn = setup();
        let custom = create_category(
            &conn,
            &ExamCategoryInput {
                name: "中性粒细胞和单核细胞检测".to_string(),
                parent_id: Some("cat_group_lab".to_string()),
                sort_order: Some(99),
            },
        )
        .unwrap();
        let hint =
            category_hint_for_text(&conn, "中性粒细胞和单核细胞检测TM 检验报告").unwrap();
        assert_eq!(hint.as_deref(), Some(custom.id.as_str()));
    }

    #[test]
    fn category_hint_keeps_legacy_keywords_but_skips_big_categories() {
        let conn = setup();
        assert_eq!(
            category_hint_for_text(&conn, "血常规检验报告")
                .unwrap()
                .as_deref(),
            Some("cat_cbc")
        );
        assert_eq!(
            category_hint_for_text(&conn, "ECG 心电图").unwrap().as_deref(),
            Some("cat_ecg")
        );
        assert_eq!(category_hint_for_text(&conn, "检验报告").unwrap(), None);
        assert_eq!(category_hint_for_text(&conn, "object 计数").unwrap(), None);
    }
}
