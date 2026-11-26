//! 非敏感系统配置读写（system_config）。禁止写入密码、密钥等秘密。

use crate::errors::AppResult;
use crate::utils;
use rusqlite::{params, Connection, OptionalExtension};

pub fn get(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM system_config WHERE key = ?1", [key], |r| {
            r.get::<_, String>(0)
        })
        .optional()?)
}

pub fn get_int(conn: &Connection, key: &str, default: i64) -> AppResult<i64> {
    Ok(get(conn, key)?
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(default))
}

pub fn set(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO system_config (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![key, value, utils::now_ms()],
    )?;
    Ok(())
}
