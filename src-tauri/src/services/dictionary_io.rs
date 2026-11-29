//! 检查字典导入 / 导出服务。
//!
//! 导出 JSON / CSV 两种格式，内容为完整分类树 + 字典项目（不含隐私与报告结果）。
//! 导入先解析预览，再在事务内按 ID 合并：
//! - 分类：按 ID 存在则更新（改名会影响项目显示口径），不存在则插入；
//! - 项目：ID 已存在则走 dict::update_item 以触发已确认结果联动重算；
//!          同名但 ID 不同按冲突策略处理；ID 不存在则保留原 ID 插入。
//! 导入前把字典两张表复制到临时备份表，任一步失败则回滚事务（备份随事务回滚消失）。

use crate::database::repository::dictionary as dict;
use crate::errors::{AppError, AppResult};
use crate::models::{ExamItemInput, ExamItemPatch};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const FORMAT_VERSION: i32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCategory {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportItem {
    pub id: String,
    pub category_id: String,
    pub standard_name: String,
    pub english_name: Option<String>,
    pub abbreviation: Option<String>,
    pub aliases: Vec<String>,
    pub default_unit: Option<String>,
    pub default_reference_text: Option<String>,
    pub default_reference_min: Option<f64>,
    pub default_reference_max: Option<f64>,
    pub result_type: String,
    pub description: Option<String>,
    /// JSON 树形导入时来自项目 sortOrder；CSV / 旧 JSON 中为 None。
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryExport {
    pub version: i32,
    pub exported_at: String,
    pub categories: Vec<ExportCategory>,
    pub items: Vec<ExportItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NestedItem {
    id: String,
    standard_name: String,
    english_name: Option<String>,
    abbreviation: Option<String>,
    aliases: Vec<String>,
    default_unit: Option<String>,
    default_reference_text: Option<String>,
    default_reference_min: Option<f64>,
    default_reference_max: Option<f64>,
    result_type: String,
    description: Option<String>,
    sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NestedCategory {
    id: String,
    name: String,
    sort_order: i64,
    level: i8,
    #[serde(default)]
    children: Vec<NestedCategory>,
    #[serde(default)]
    items: Vec<NestedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NestedExport {
    version: i32,
    exported_at: String,
    categories: Vec<NestedCategory>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum RawDictionaryExport {
    Flat(DictionaryExport),
    Nested(NestedExport),
}

impl RawDictionaryExport {
    fn version(&self) -> i32 {
        match self {
            Self::Flat(data) => data.version,
            Self::Nested(data) => data.version,
        }
    }

    fn into_flat(self) -> DictionaryExport {
        match self {
            Self::Flat(data) => data,
            Self::Nested(data) => {
                let version = data.version;
                let exported_at = data.exported_at;
                let mut categories = Vec::new();
                let mut items = Vec::new();
                for category in data.categories {
                    flatten_nested_category(category, None, &mut categories, &mut items);
                }
                DictionaryExport {
                    version,
                    exported_at,
                    categories,
                    items,
                }
            }
        }
    }
}

fn flatten_nested_category(
    category: NestedCategory,
    parent_id: Option<String>,
    categories: &mut Vec<ExportCategory>,
    items: &mut Vec<ExportItem>,
) {
    let id = category.id;
    categories.push(ExportCategory {
        id: id.clone(),
        name: category.name,
        parent_id,
        sort_order: category.sort_order,
    });
    for item in category.items {
        items.push(ExportItem {
            id: item.id,
            category_id: id.clone(),
            standard_name: item.standard_name,
            english_name: item.english_name,
            abbreviation: item.abbreviation,
            aliases: item.aliases,
            default_unit: item.default_unit,
            default_reference_text: item.default_reference_text,
            default_reference_min: item.default_reference_min,
            default_reference_max: item.default_reference_max,
            result_type: item.result_type,
            description: item.description,
            sort_order: Some(item.sort_order),
        });
    }
    for child in category.children {
        flatten_nested_category(child, Some(id.clone()), categories, items);
    }
}

fn build_nested_category(
    category: &ExportCategory,
    level: i8,
    children_by_parent: &HashMap<String, Vec<&ExportCategory>>,
    items_by_category: &HashMap<String, Vec<&ExportItem>>,
) -> NestedCategory {
    let mut children: Vec<NestedCategory> = children_by_parent
        .get(&category.id)
        .map(|list| {
            list.iter()
                .map(|child| build_nested_category(child, level + 1, children_by_parent, items_by_category))
                .collect()
        })
        .unwrap_or_default();
    children.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.name.cmp(&b.name)));

    let mut items: Vec<NestedItem> = items_by_category
        .get(&category.id)
        .map(|list| {
            list.iter()
                .map(|item| NestedItem {
                    id: item.id.clone(),
                    standard_name: item.standard_name.clone(),
                    english_name: item.english_name.clone(),
                    abbreviation: item.abbreviation.clone(),
                    aliases: item.aliases.clone(),
                    default_unit: item.default_unit.clone(),
                    default_reference_text: item.default_reference_text.clone(),
                    default_reference_min: item.default_reference_min,
                    default_reference_max: item.default_reference_max,
                    result_type: item.result_type.clone(),
                    description: item.description.clone(),
                    sort_order: item.sort_order.unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    items.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.standard_name.cmp(&b.standard_name)));

    NestedCategory {
        id: category.id.clone(),
        name: category.name.clone(),
        sort_order: category.sort_order,
        level,
        children,
        items,
    }
}

fn to_nested(data: &DictionaryExport) -> NestedExport {
    let all_ids: HashSet<String> = data.categories.iter().map(|c| c.id.clone()).collect();
    let mut children_by_parent: HashMap<String, Vec<&ExportCategory>> = HashMap::new();
    for category in &data.categories {
        if let Some(parent_id) = category.parent_id.as_deref().filter(|v| !v.trim().is_empty()) {
            if all_ids.contains(parent_id) {
                children_by_parent
                    .entry(parent_id.to_string())
                    .or_default()
                    .push(category);
            }
        }
    }
    let mut items_by_category: HashMap<String, Vec<&ExportItem>> = HashMap::new();
    for item in &data.items {
        items_by_category
            .entry(item.category_id.clone())
            .or_default()
            .push(item);
    }

    let mut roots: Vec<&ExportCategory> = data
        .categories
        .iter()
        .filter(|c| {
            c.parent_id
                .as_deref()
                .filter(|v| !v.trim().is_empty() && all_ids.contains(*v))
                .is_none()
        })
        .collect();
    roots.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.name.cmp(&b.name)));

    NestedExport {
        version: data.version,
        exported_at: data.exported_at.clone(),
        categories: roots
            .into_iter()
            .map(|c| build_nested_category(c, 1, &children_by_parent, &items_by_category))
            .collect(),
    }
}

fn parse_json_export(text: &str) -> AppResult<DictionaryExport> {
    let raw: RawDictionaryExport =
        serde_json::from_str(text).map_err(|e| AppError::validation(format!("JSON 格式不正确：{e}")))?;
    if raw.version() > FORMAT_VERSION {
        return Err(AppError::validation(format!(
            "文件版本 {} 高于当前支持的版本 {FORMAT_VERSION}。",
            raw.version()
        )));
    }
    Ok(raw.into_flat())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConflictStrategy {
    Skip,
    Overwrite,
    Append,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub format: String,
    pub category_count: usize,
    pub item_count: usize,
    /// 标准名相同但 ID 不同的项目（需要选择冲突策略）。
    pub conflicts: Vec<String>,
    /// 分类名相同但 ID 不同的分类（总是按本地保留处理）。
    pub category_conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub categories_added: usize,
    pub categories_updated: usize,
    pub items_added: usize,
    pub items_updated: usize,
    pub items_skipped: usize,
    pub backup_tables: usize,
}

/* ------------------------------ 读取字典 ------------------------------ */

fn load(conn: &Connection) -> AppResult<DictionaryExport> {
    let mut stmt = conn.prepare(
        "SELECT id, name, parent_id, sort_order FROM examination_category
         ORDER BY sort_order ASC, name ASC",
    )?;
    let categories = stmt
        .query_map([], |row| {
            Ok(ExportCategory {
                id: row.get(0)?,
                name: row.get(1)?,
                parent_id: row.get(2)?,
                sort_order: row.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut stmt = conn.prepare(
        "SELECT id, category_id, standard_name, english_name, abbreviation, aliases,
                default_unit, default_reference_text, default_reference_min,
                default_reference_max, result_type, description, sort_order
         FROM examination_item ORDER BY category_id, sort_order, standard_name",
    )?;
    let items = stmt
        .query_map([], |row| {
            let aliases_text: String = row.get(5)?;
            Ok(ExportItem {
                id: row.get(0)?,
                category_id: row.get(1)?,
                standard_name: row.get(2)?,
                english_name: row.get(3)?,
                abbreviation: row.get(4)?,
                aliases: aliases_text
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
                    .collect(),
                default_unit: row.get(6)?,
                default_reference_text: row.get(7)?,
                default_reference_min: row.get(8)?,
                default_reference_max: row.get(9)?,
                result_type: row.get(10)?,
                description: row.get(11)?,
                sort_order: Some(row.get(12)?),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(DictionaryExport {
        version: FORMAT_VERSION,
        exported_at: crate::utils::now_text(),
        categories,
        items,
    })
}

/* ------------------------------ 序列化 ------------------------------ */

fn csv_escape(text: &str) -> String {
    if text.contains(',') || text.contains('"') || text.contains('\n') {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// 极简 CSV 字段切分（支持引号包裹与双引号转义，不支持嵌入换行）。
fn csv_split(line: &str) -> AppResult<Vec<String>> {
    let mut fields = Vec::new();
    let mut buf = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    buf.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                buf.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(std::mem::take(&mut buf));
        } else {
            buf.push(c);
        }
    }
    if in_quotes {
        return Err(AppError::validation("CSV 文件存在未闭合的引号。"));
    }
    fields.push(buf);
    Ok(fields)
}

fn opt(v: Option<&String>) -> String {
    v.map(|s| s.as_str()).unwrap_or("").to_string()
}

fn to_csv(data: &DictionaryExport) -> String {
    let mut out = String::new();
    out.push_str("#CATEGORY\n");
    out.push_str("id,name,parentId,sortOrder\n");
    for c in &data.categories {
        out.push_str(&format!(
            "{},{},{},{}\n",
            csv_escape(&c.id),
            csv_escape(&c.name),
            csv_escape(c.parent_id.as_deref().unwrap_or("")),
            c.sort_order
        ));
    }
    out.push_str("#ITEM\n");
    out.push_str(
        "id,categoryId,standardName,englishName,abbreviation,aliases,defaultUnit,\
         defaultReferenceText,defaultReferenceMin,defaultReferenceMax,resultType,description\n",
    );
    for i in &data.items {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&i.id),
            csv_escape(&i.category_id),
            csv_escape(&i.standard_name),
            csv_escape(&opt(i.english_name.as_ref())),
            csv_escape(&opt(i.abbreviation.as_ref())),
            csv_escape(&i.aliases.join(",")),
            csv_escape(&opt(i.default_unit.as_ref())),
            csv_escape(&opt(i.default_reference_text.as_ref())),
            i.default_reference_min.map(|v| v.to_string()).unwrap_or_default(),
            i.default_reference_max.map(|v| v.to_string()).unwrap_or_default(),
            csv_escape(&i.result_type),
            csv_escape(&opt(i.description.as_ref())),
        ));
    }
    out
}

fn num(v: &str) -> Option<f64> {
    let t = v.trim();
    if t.is_empty() {
        None
    } else {
        t.parse::<f64>().ok()
    }
}

fn non_empty(v: &str) -> Option<String> {
    let t = v.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

fn from_csv(text: &str) -> AppResult<DictionaryExport> {
    let mut categories = Vec::new();
    let mut items = Vec::new();
    let mut section = "";
    let mut header_seen = std::collections::HashSet::new();

    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with("#CATEGORY") {
            section = "category";
            continue;
        }
        if line.starts_with("#ITEM") {
            section = "item";
            continue;
        }
        let fields = csv_split(line)
            .map_err(|e| AppError::validation(format!("CSV 第 {} 行：{e}", idx + 1)))?;
        if section.is_empty() {
            return Err(AppError::validation(
                "CSV 缺少 #CATEGORY / #ITEM 段落标记。",
            ));
        }
        // 跳过各段表头
        if !header_seen.contains(section) {
            header_seen.insert(section.to_string());
            continue;
        }
        if section == "category" {
            if fields.len() < 4 {
                return Err(AppError::validation(format!(
                    "CSV 第 {} 行分类列数不足。",
                    idx + 1
                )));
            }
            categories.push(ExportCategory {
                id: fields[0].trim().to_string(),
                name: fields[1].trim().to_string(),
                parent_id: non_empty(&fields[2]),
                sort_order: fields[3].trim().parse::<i64>().unwrap_or(0),
            });
        } else {
            if fields.len() < 12 {
                return Err(AppError::validation(format!(
                    "CSV 第 {} 行项目列数不足。",
                    idx + 1
                )));
            }
            items.push(ExportItem {
                id: fields[0].trim().to_string(),
                category_id: fields[1].trim().to_string(),
                standard_name: fields[2].trim().to_string(),
                english_name: non_empty(&fields[3]),
                abbreviation: non_empty(&fields[4]),
                aliases: fields[5]
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
                    .collect(),
                default_unit: non_empty(&fields[6]),
                default_reference_text: non_empty(&fields[7]),
                default_reference_min: num(&fields[8]),
                default_reference_max: num(&fields[9]),
                result_type: non_empty(&fields[10]).unwrap_or_else(|| "numeric".into()),
                description: non_empty(&fields[11]),
                sort_order: None,
            });
        }
    }
    if categories.is_empty() && items.is_empty() {
        return Err(AppError::validation("CSV 文件中没有可导入的分类或项目。"));
    }
    Ok(DictionaryExport {
        version: FORMAT_VERSION,
        exported_at: String::new(),
        categories,
        items,
    })
}

/* ------------------------------ 对外命令实现 ------------------------------ */

pub fn export_dictionary(conn: &Connection, target: &str, format: &str) -> AppResult<usize> {
    if target.trim().is_empty() {
        return Err(AppError::validation("请先选择导出文件的保存位置。"));
    }
    let data = load(conn)?;
    let content = match format.to_ascii_lowercase().as_str() {
        "json" => serde_json::to_string_pretty(&to_nested(&data))
            .map_err(|e| AppError::internal(format!("生成 JSON 失败：{e}")))?,
        "csv" => to_csv(&data),
        other => {
            return Err(AppError::validation(format!(
                "不支持的导出格式：{other}（仅支持 json / csv）。"
            )))
        }
    };
    std::fs::write(Path::new(target), content)
        .map_err(|e| AppError::io_err(format!("写入字典文件失败：{e}")))?;
    Ok(data.items.len())
}

pub fn parse_import(path: &str) -> AppResult<(DictionaryExport, String, ImportPreview)> {
    if path.trim().is_empty() {
        return Err(AppError::validation("请先选择要导入的字典文件。"));
    }
    let p = Path::new(path);
    if !p.exists() {
        return Err(AppError::validation("所选文件不存在。"));
    }
    let bytes = std::fs::read(p)
        .map_err(|e| AppError::io_err(format!("读取字典文件失败：{e}")))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(AppError::validation("字典文件不能超过 8 MB。"));
    }
    let lower = path.to_ascii_lowercase();
    let (data, format) = if lower.ends_with(".csv") {
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::validation("CSV 文件必须是 UTF-8 编码。"))?;
        (from_csv(&text)?, "csv".to_string())
    } else if lower.ends_with(".json") {
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::validation("JSON 文件必须是 UTF-8 编码。"))?;
        (parse_json_export(&text)?, "json".to_string())
    } else {
        return Err(AppError::validation("仅支持 .json 或 .csv 文件。"));
    };

    // 预览冲突：这里只用文件自身数据，不访问数据库。
    let mut names = std::collections::HashSet::new();
    let mut conflicts = Vec::new();
    for it in &data.items {
        if it.id.trim().is_empty() || it.standard_name.trim().is_empty() {
            return Err(AppError::validation("文件中存在缺少 ID 或标准名的项目。"));
        }
        if !names.insert(it.standard_name.trim().to_string()) {
            conflicts.push(it.standard_name.trim().to_string());
        }
    }
    let mut cat_names = std::collections::HashSet::new();
    let mut cat_conflicts = Vec::new();
    for c in &data.categories {
        if c.id.trim().is_empty() || c.name.trim().is_empty() {
            return Err(AppError::validation("文件中存在缺少 ID 或名称的分类。"));
        }
        if !cat_names.insert(c.name.trim().to_string()) {
            cat_conflicts.push(c.name.trim().to_string());
        }
    }

    let preview = ImportPreview {
        format: format.clone(),
        category_count: data.categories.len(),
        item_count: data.items.len(),
        conflicts,
        category_conflicts: cat_conflicts,
    };
    Ok((data, format, preview))
}

pub fn preview_import(path: &str) -> AppResult<ImportPreview> {
    let (_, _, preview) = parse_import(path)?;
    Ok(preview)
}

/// 在事务内导入；调用方需保证 connection 处于事务中。
pub fn import_dictionary(
    conn: &Connection,
    data: &DictionaryExport,
    strategy: &ConflictStrategy,
) -> AppResult<ImportResult> {
    let mut result = ImportResult {
        categories_added: 0,
        categories_updated: 0,
        items_added: 0,
        items_updated: 0,
        items_skipped: 0,
        backup_tables: 0,
    };

    // 导入前备份字典两张表（随事务一起提交；失败则回滚不留备份）。
    for table in ["examination_category", "examination_item"] {
        let backup = format!("{table}_dict_import_backup");
        conn.execute(&format!("DROP TABLE IF EXISTS {backup}"), [])?;
        conn.execute(
            &format!("CREATE TABLE {backup} AS SELECT * FROM {table}"),
            [],
        )?;
        result.backup_tables += 1;
    }

    // 分类：先建父类再建子类（按 parent_id 依赖排序，多轮推进）。
    let mut pending: Vec<&ExportCategory> = data.categories.iter().collect();
    let mut progress = true;
    while progress && !pending.is_empty() {
        progress = false;
        let mut remaining = Vec::new();
        for c in pending {
            let parent_ready = c
                .parent_id
                .as_deref()
                .map(|pid| {
                    data.categories.iter().any(|x| x.id == pid)
                        && !remaining.iter().any(|x: &&ExportCategory| x.id == pid)
                })
                .unwrap_or(true);
            if !parent_ready {
                remaining.push(c);
                continue;
            }
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM examination_category WHERE id = ?1)",
                params![c.id],
                |row| row.get::<_, i64>(0),
            )? == 1;
            dict::upsert_category_preserving_id(
                conn,
                &c.id,
                &c.name,
                c.parent_id.as_deref(),
                c.sort_order,
            )?;
            if exists {
                result.categories_updated += 1;
            } else {
                result.categories_added += 1;
            }
            progress = true;
        }
        pending = remaining;
    }
    if !pending.is_empty() {
        return Err(AppError::validation(
            "分类层级存在循环引用，无法导入。",
        ));
    }

    // 项目：先按 ID 精确匹配，再按标准名匹配处理冲突。
    for it in &data.items {
        let id_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM examination_item WHERE id = ?1)",
            params![it.id],
            |row| row.get::<_, i64>(0),
        )? == 1;

        let input = ExamItemInput {
            category_id: it.category_id.clone(),
            standard_name: it.standard_name.clone(),
            english_name: it.english_name.clone(),
            abbreviation: it.abbreviation.clone(),
            aliases: it.aliases.clone(),
            default_unit: it.default_unit.clone(),
            default_reference_text: it.default_reference_text.clone(),
            default_reference_min: it.default_reference_min,
            default_reference_max: it.default_reference_max,
            result_type: Some(it.result_type.clone()),
            description: it.description.clone(),
            sort_order: it.sort_order,
        };

        if id_exists {
            // 覆盖已有定义：走 update_item 触发已确认结果联动。
            dict::update_item(
                conn,
                &it.id,
                &ExamItemPatch {
                    category_id: Some(input.category_id),
                    standard_name: Some(input.standard_name),
                    english_name: Some(input.english_name.unwrap_or_default()),
                    abbreviation: Some(input.abbreviation.unwrap_or_default()),
                    aliases: Some(input.aliases),
                    default_unit: Some(input.default_unit.unwrap_or_default()),
                    default_reference_text: Some(input.default_reference_text.unwrap_or_default()),
                    default_reference_min: input.default_reference_min,
                    default_reference_max: input.default_reference_max,
                    result_type: input.result_type,
                    description: Some(input.description.unwrap_or_default()),
                    sort_order: input.sort_order,
                },
            )?;
            result.items_updated += 1;
            continue;
        }

        // ID 不存在：检查标准名是否已被占用。
        let name_owner: Option<String> = conn
            .query_row(
                "SELECT id FROM examination_item WHERE standard_name = ?1 LIMIT 1",
                params![it.standard_name.trim().to_string()],
                |row| row.get(0),
            )
            .optional()?;
        match (name_owner, strategy) {
            (Some(_), ConflictStrategy::Skip) => {
                result.items_skipped += 1;
            }
            (Some(owner), ConflictStrategy::Overwrite) => {
                dict::update_item(
                    conn,
                    &owner,
                    &ExamItemPatch {
                        category_id: Some(input.category_id),
                        standard_name: Some(input.standard_name),
                        english_name: Some(input.english_name.unwrap_or_default()),
                        abbreviation: Some(input.abbreviation.unwrap_or_default()),
                        aliases: Some(input.aliases),
                        default_unit: Some(input.default_unit.unwrap_or_default()),
                        default_reference_text: Some(input.default_reference_text.unwrap_or_default()),
                        default_reference_min: input.default_reference_min,
                        default_reference_max: input.default_reference_max,
                        result_type: input.result_type,
                        description: Some(input.description.unwrap_or_default()),
                        sort_order: input.sort_order,
                    },
                )?;
                result.items_updated += 1;
            }
            (Some(_), ConflictStrategy::Append) => {
                let mut candidate = it.standard_name.trim().to_string();
                let mut n = 2;
                loop {
                    let taken: bool = conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM examination_item WHERE standard_name = ?1)",
                        params![candidate],
                        |row| row.get::<_, i64>(0),
                    )? == 1;
                    if !taken {
                        break;
                    }
                    candidate = format!("{}（导入{}）", it.standard_name.trim(), n);
                    n += 1;
                }
                let mut appended = input.clone();
                appended.standard_name = candidate;
                dict::insert_item_preserving_id(conn, &appended, &it.id)?;
                result.items_added += 1;
            }
            (None, _) => {
                dict::insert_item_preserving_id(conn, &input, &it.id)?;
                result.items_added += 1;
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_round_trip() {
        let data = DictionaryExport {
            version: FORMAT_VERSION,
            exported_at: String::new(),
            categories: vec![ExportCategory {
                id: "cat_1".into(),
                name: "血常规,常规".into(),
                parent_id: None,
                sort_order: 10,
            }],
            items: vec![ExportItem {
                id: "item_1".into(),
                category_id: "cat_1".into(),
                standard_name: "白细胞计数".into(),
                english_name: Some("WBC".into()),
                abbreviation: None,
                aliases: vec!["白细胞".into(), "WBC".into()],
                default_unit: Some("10^9/L".into()),
                default_reference_text: Some("3.5-9.5".into()),
                default_reference_min: Some(3.5),
                default_reference_max: Some(9.5),
                result_type: "numeric".into(),
                description: None,
                sort_order: Some(10),
            }],
        };
        let csv = to_csv(&data);
        let parsed = from_csv(&csv).unwrap();
        assert_eq!(parsed.categories.len(), 1);
        assert_eq!(parsed.categories[0].name, "血常规,常规");
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].aliases, vec!["白细胞", "WBC"]);
        assert_eq!(parsed.items[0].default_reference_min, Some(3.5));
    }

    #[test]
    fn json_nested_round_trip_keeps_direct_items() {
        let data = DictionaryExport {
            version: FORMAT_VERSION,
            exported_at: "2026-01-01 00:00:00".into(),
            categories: vec![
                ExportCategory {
                    id: "root".into(),
                    name: "检验报告".into(),
                    parent_id: None,
                    sort_order: 10,
                },
                ExportCategory {
                    id: "sub".into(),
                    name: "血常规".into(),
                    parent_id: Some("root".into()),
                    sort_order: 10,
                },
            ],
            items: vec![
                ExportItem {
                    id: "i_direct".into(),
                    category_id: "root".into(),
                    standard_name: "直接挂一级".into(),
                    english_name: None,
                    abbreviation: None,
                    aliases: vec![],
                    default_unit: None,
                    default_reference_text: None,
                    default_reference_min: None,
                    default_reference_max: None,
                    result_type: "numeric".into(),
                    description: None,
                    sort_order: Some(10),
                },
                ExportItem {
                    id: "i_sub".into(),
                    category_id: "sub".into(),
                    standard_name: "白细胞".into(),
                    english_name: Some("WBC".into()),
                    abbreviation: Some("WBC".into()),
                    aliases: vec![],
                    default_unit: Some("10^9/L".into()),
                    default_reference_text: Some("3.5-9.5".into()),
                    default_reference_min: Some(3.5),
                    default_reference_max: Some(9.5),
                    result_type: "numeric".into(),
                    description: None,
                    sort_order: Some(20),
                },
            ],
        };

        let json = serde_json::to_string_pretty(&to_nested(&data)).unwrap();
        assert!(!json.contains("parentId"));
        assert!(!json.contains("categoryId"));
        assert!(json.contains("\"level\": 1"));
        assert!(json.contains("\"level\": 2"));
        assert!(json.contains("\"sortOrder\": 20"));

        let parsed = parse_json_export(&json).unwrap();
        assert_eq!(parsed.categories.len(), 2);
        assert_eq!(parsed.items.len(), 2);
        assert!(parsed.items.iter().any(|i| i.id == "i_direct" && i.category_id == "root"));
        assert!(parsed.items.iter().any(|i| i.id == "i_sub" && i.category_id == "sub"));
    }

    #[test]
    fn legacy_flat_json_import_is_supported() {
        let json = r#"{
            "version": 1,
            "exportedAt": "old",
            "categories": [{"id":"c","name":"血常规","parentId":null,"sortOrder":10}],
            "items": [{
                "id":"i","categoryId":"c","standardName":"白细胞","englishName":null,
                "abbreviation":null,"aliases":[],"defaultUnit":null,
                "defaultReferenceText":null,"defaultReferenceMin":null,
                "defaultReferenceMax":null,"resultType":"numeric","description":null
            }]
        }"#;
        let parsed = parse_json_export(json).unwrap();
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].sort_order, None);
    }

    #[test]
    fn csv_split_handles_quotes() {
        let fields = csv_split("a,\"b,c\",\"d\"\"e\"").unwrap();
        assert_eq!(fields, vec!["a", "b,c", "d\"e"]);
    }
}
