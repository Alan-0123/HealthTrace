//! 检测项目字典仓储层。
//!
//! 字典为公共参考数据：运行期允许受控维护（新增/编辑/删除），
//! 但删除正式结果仍在引用的项目会被拒绝，避免破坏趋势聚合口径。

use crate::errors::{AppError, AppResult};
use crate::models::{ExamCategory, ExamItem, ExamItemInput, ExamItemPatch};
use crate::utils;
use rusqlite::{params, Connection, OptionalExtension};

const RESULT_TYPES: [&str; 2] = ["numeric", "qualitative"];

/// 由报告类型推导候选分类 ID，用于在血常规/尿常规等同代号跨类型场景下优先匹配本类项目。
pub fn category_for_report_type(report_type: &str) -> Option<&'static str> {
    if report_type.contains("血常规") {
        Some("cat_cbc")
    } else if report_type.contains("尿常规") {
        Some("cat_urine")
    } else if report_type.contains("肝功能") {
        Some("cat_liver")
    } else if report_type.contains("肾功能") {
        Some("cat_kidney")
    } else if report_type.contains("血脂") {
        Some("cat_lipid")
    } else if report_type.contains("血糖") {
        Some("cat_glucose")
    } else if report_type.contains("电解质") {
        Some("cat_electrolyte")
    } else {
        None
    }
}

pub fn categories(conn: &Connection) -> AppResult<Vec<ExamCategory>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.name, c.sort_order,
                (SELECT COUNT(*) FROM examination_item i WHERE i.category_id = c.id)
         FROM examination_category c ORDER BY c.sort_order ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(ExamCategory {
            id: row.get(0)?,
            name: row.get(1)?,
            sort_order: row.get(2)?,
            item_count: row.get(3)?,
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
                i.aliases, i.default_unit, i.result_type, i.description
         FROM examination_item i
         JOIN examination_category c ON c.id = i.category_id
         WHERE (?1 IS NULL OR i.category_id = ?1)
         ORDER BY c.sort_order ASC, i.standard_name ASC",
    )?;
    let rows = stmt.query_map(params![category_id], |row| {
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
            result_type: row.get(8)?,
            description: row.get(9)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 依据项目名称或缩写匹配标准项目 ID。
///
/// 匹配顺序：先在 `category_hint` 指定的分类内按 名称 → 缩写 → 同义词 查找；
/// 若未命中再在全局范围内查找。这样可在血常规与尿常规共用 WBC/RBC 等代号时，
/// 依据报告类型正确归属到对应项目，避免跨类型错误合并趋势。
pub fn match_item(
    conn: &Connection,
    name: &str,
    code: Option<&str>,
    category_hint: Option<&str>,
) -> AppResult<Option<String>> {
    let name = name.trim();
    let code = code.map(|c| c.trim()).filter(|c| !c.is_empty());
    let candidates: Vec<&str> = [Some(name), code].into_iter().flatten().collect();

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
                        params![cand, cat],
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
                        [cand],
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
                i.aliases, i.default_unit, i.result_type, i.description
         FROM examination_item i
         JOIN examination_category c ON c.id = i.category_id
         WHERE i.id = ?1",
    )?;
    let mut rows = stmt.query_map([item_id], |row| {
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
            result_type: row.get(8)?,
            description: row.get(9)?,
        })
    })?;
    rows.next()
        .transpose()?
        .ok_or_else(|| AppError::not_found("字典项目不存在或已被删除。"))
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
    conn.execute(
        "INSERT INTO examination_item
         (id, category_id, standard_name, english_name, abbreviation, aliases,
          default_unit, result_type, description, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            category_id,
            standard_name,
            input.english_name.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            input.abbreviation.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            aliases,
            input.default_unit.as_deref().map(str::trim).filter(|v| !v.is_empty()),
            result_type,
            input.description.as_deref().map(str::trim).filter(|v| !v.is_empty()),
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

    conn.execute(
        "UPDATE examination_item SET
            category_id = ?1,
            standard_name = ?2,
            english_name = ?3,
            abbreviation = ?4,
            aliases = ?5,
            default_unit = ?6,
            result_type = ?7,
            description = ?8
         WHERE id = ?9",
        params![
            category_id,
            standard_name,
            clear(&patch.english_name, &current.english_name),
            clear(&patch.abbreviation, &current.abbreviation),
            aliases.join(","),
            clear(&patch.default_unit, &current.default_unit),
            result_type,
            clear(&patch.description, &current.description),
            item_id
        ],
    )?;
    get_item(conn, item_id)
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

/// 编辑字典分类名称。
pub fn update_category(conn: &Connection, category_id: &str, name: &str) -> AppResult<ExamCategory> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("分类名称不能为空。"));
    }
    let exists: Option<String> = conn
        .query_row(
            "SELECT id FROM examination_category WHERE id = ?1",
            [category_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(AppError::not_found("字典分类不存在或已被删除。"));
    }
    let duplicated: Option<String> = conn
        .query_row(
            "SELECT id FROM examination_category WHERE name = ?1 AND id != ?2 LIMIT 1",
            params![trimmed, category_id],
            |row| row.get(0),
        )
        .optional()?;
    if duplicated.is_some() {
        return Err(AppError::conflict(format!("已存在同名分类「{trimmed}」。")));
    }
    conn.execute(
        "UPDATE examination_category SET name = ?1 WHERE id = ?2",
        params![trimmed, category_id],
    )?;
    categories(conn)?
        .into_iter()
        .find(|c| c.id == category_id)
        .ok_or_else(|| AppError::internal("分类更新后回读失败。"))
}

/// 删除字典分类。分类下仍有项目时拒绝。
pub fn delete_category(conn: &Connection, category_id: &str) -> AppResult<()> {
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
            result_type: None,
            description: None,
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
        let renamed = update_category(&conn, "cat_other", "特殊检查").unwrap();
        assert_eq!(renamed.name, "特殊检查");

        // 分类下有项目时禁止删除。
        let err = delete_category(&conn, "cat_cbc").unwrap_err();
        assert!(err.message.contains("个项目"));

        // 空分类（改名后的 cat_other 没有项目）可删除。
        assert!(delete_category(&conn, "cat_other").is_ok());
        let names: Vec<String> = {
            let mut stmt = conn.prepare("SELECT name FROM examination_category ORDER BY sort_order").unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.filter_map(|r| r.ok()).collect()
        };
        assert!(!names.contains(&"特殊检查".to_string()));

        // 分类名重复校验。
        let err = update_category(&conn, "cat_cbc", "尿常规").unwrap_err();
        assert!(err.message.contains("同名分类"));
    }

    #[test]
    fn match_item_finds_newly_created_item() {
        let conn = setup();
        let item = create_item(&conn, &input("超敏C反应蛋白", "cat_cbc")).unwrap();
        let found = match_item(&conn, "别名一", Some("TEST"), Some("cat_cbc")).unwrap();
        assert_eq!(found.as_deref(), Some(item.id.as_str()));
    }
}
