//! 明文副本导出：把加密库解密导出为未加密的 SQLite 副本（仅在用户本机、已知主密码时使用）。
//!
//! 复用项目自身的密钥派生与 SQLCipher 打开逻辑，保证参数与实际加密完全一致。
//! 导出的明文文件不经过任何应用内命令写入用户数据目录，路径由外部显式指定。
//! 用途：Navicat 等第三方工具查看；用完必须彻底删除明文文件。

use crate::database::connection::open_encrypted;
use crate::errors::{AppError, AppResult};
use crate::security;
use crate::models::ExamExportPayload;
use crate::state::MetaFile;
use crate::utils;
use std::fs;
use std::path::Path;

/// 把指定数据目录里的加密库导出为明文 SQLite 副本。
///
/// 返回 `sqlite_master` 中的对象数量，用于验证密钥正确、导出完整。
/// `data_dir` 需含 `meta.json` 与 `healthtrace.db`；`out_path` 必须指向数据目录之外的位置。
pub fn export_plain_copy(data_dir: &Path, password: &str, out_path: &Path) -> AppResult<i64> {
    let db_path = data_dir.join(crate::database::DB_FILE_NAME);
    let meta_path = data_dir.join(crate::state::META_FILE_NAME);

    if !db_path.is_file() || !meta_path.is_file() {
        return Err(AppError::not_initialized());
    }

    let raw_meta = fs::read_to_string(&meta_path)
        .map_err(|e| AppError::io_err(format!("读取 meta.json 失败：{e}")))?;
    let meta: MetaFile = serde_json::from_str(&raw_meta)
        .map_err(|e| AppError::internal(format!("解析 meta.json 失败：{e}")))?;
    let salt = utils::base64_decode(&meta.salt)?;
    let keys = security::derive_keys(password, &salt)?;

    // 以项目同一套参数打开；错误密钥会在 sqlite_master 查询处失败。
    let conn = open_encrypted(&db_path, &keys.db_key)?;
    // 合并 WAL，避免复制时遗漏尚未 checkpoint 的页。
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;

    let objects: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get(0))?;

    // 防止把明文副本写进数据目录，避免被备份/同步带走。
    let out_abs = if out_path.is_absolute() {
        out_path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| AppError::io_err(format!("读取当前目录失败：{e}")))?
            .join(out_path)
    };
    if out_abs.starts_with(data_dir) {
        return Err(AppError::validation(
            "明文副本不能写进数据目录，请指定数据目录之外的路径。",
        ));
    }
    if let Some(parent) = out_abs.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::io_err(format!("创建输出目录失败：{e}")))?;
    }
    // SQLite ATTACH 不会覆盖已存在文件，先清理旧副本，避免混入历史数据。
    if out_abs.exists() {
        fs::remove_file(&out_abs)
            .map_err(|e| AppError::io_err(format!("删除旧明文副本失败：{e}")))?;
    }

    // KEY '' 表示附加一个未加密数据库；sqlcipher_export 会整体迁移已解密内容。
    let out_sql = out_abs.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("ATTACH DATABASE '{out_sql}' AS ht_plain KEY '';"))?;
    conn.execute_batch("SELECT sqlcipher_export('ht_plain');")?;
    conn.execute_batch("DETACH DATABASE ht_plain;")?;

    Ok(objects)
}

fn csv_field(value: &str) -> String {
    if value.chars().any(|c| matches!(c, ',' | '"' | '\n' | '\r')) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// 将通用导出网格写为 UTF-8 BOM CSV（Excel 双击直接打开不乱码）。
/// PDF / PNG / JPG 由前端用同一份网格生成，确保四种格式内容一致。
pub fn write_export_csv(payload: &ExamExportPayload, target: &Path) -> AppResult<()> {
    let mut out = String::from("\u{feff}");
    out.push_str(
        &payload
            .columns
            .iter()
            .map(|c| csv_field(&c.label))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for row in &payload.rows {
        out.push_str(
            &row.iter()
                .map(|v| csv_field(v))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| AppError::io_err(format!("创建导出目录失败：{e}")))?;
        }
    }
    fs::write(target, out.as_bytes())
        .map_err(|e| AppError::io_err(format!("写入导出文件失败：{e}")))?;
    Ok(())
}
