//! 备份记录仓储层。

use crate::errors::AppResult;
use crate::models::BackupRecord;
use crate::utils;
use rusqlite::{params, Connection, OptionalExtension, Row};

fn map_record(row: &Row<'_>) -> rusqlite::Result<BackupRecord> {
    Ok(BackupRecord {
        id: row.get(0)?,
        file_name: row.get(1)?,
        file_path: row.get(2)?,
        size: row.get(3)?,
        sha256: row.get(4)?,
        includes_files: row.get::<_, i64>(5)? != 0,
        report_count: row.get(6)?,
        file_count: row.get(7)?,
        status: row.get(8)?,
        created_at: row.get(9)?,
    })
}

pub fn insert(
    conn: &Connection,
    file_name: &str,
    file_path: &str,
    size: i64,
    sha256: &str,
    includes_files: bool,
    report_count: i64,
    file_count: i64,
    status: &str,
    source: &str,
) -> AppResult<String> {
    let id = utils::new_id();
    conn.execute(
        "INSERT INTO backup_record
         (id, file_name, file_path, size, sha256, includes_files, report_count, file_count, status, source, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            file_name,
            file_path,
            size,
            sha256,
            if includes_files { 1 } else { 0 },
            report_count,
            file_count,
            status,
            source,
            utils::now_ms()
        ],
    )?;
    Ok(id)
}

/// 列出指定来源的备份记录（按时间倒序），供自动备份清理使用。
pub fn list_by_source(conn: &Connection, source: &str) -> AppResult<Vec<BackupRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, file_name, file_path, size, sha256, includes_files, report_count,
                file_count, status, created_at
         FROM backup_record WHERE source = ?1 ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map([source], map_record)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 按 id 查询单条备份记录，供删除流程取得真实文件路径。
pub fn find_by_id(conn: &Connection, id: &str) -> AppResult<Option<BackupRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, file_name, file_path, size, sha256, includes_files, report_count,
                file_count, status, created_at
         FROM backup_record WHERE id = ?1",
    )?;
    Ok(stmt.query_row([id], map_record).optional()?)
}

/// 删除一条备份记录（仅记录，文件由调用方另行删除）。
pub fn delete(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM backup_record WHERE id = ?1", [id])?;
    Ok(())
}

pub fn list(conn: &Connection, limit: i64) -> AppResult<Vec<BackupRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, file_name, file_path, size, sha256, includes_files, report_count,
                file_count, status, created_at
         FROM backup_record ORDER BY created_at DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], map_record)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn latest(conn: &Connection) -> AppResult<Option<BackupRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, file_name, file_path, size, sha256, includes_files, report_count,
                file_count, status, created_at
         FROM backup_record ORDER BY created_at DESC LIMIT 1",
    )?;
    Ok(stmt.query_row([], map_record).optional()?)
}

pub fn summary(conn: &Connection) -> AppResult<(i64, i64)> {
    let row = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(size), 0) FROM backup_record WHERE status = 'success'",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    )?;
    Ok(row)
}
