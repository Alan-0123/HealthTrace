//! 加密数据库连接层。所有 SQLCipher 初始化细节集中在此，业务层只拿到 `Connection`。

use crate::errors::{AppError, AppResult};
use crate::utils;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

pub const DB_FILE_NAME: &str = "healthtrace.db";

/// 以原始密钥（32 字节）打开加密数据库。
///
/// 关键顺序：`PRAGMA key` 必须在任何语句读写数据库内容之前执行。
pub fn open_encrypted(path: &Path, db_key: &[u8; 32]) -> AppResult<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;

    apply_key(&conn, db_key)?;

    // 必须先确认运行的是真正的 SQLCipher，否则后续“加密”只是普通 SQLite。
    if cipher_version(&conn).is_none() {
        return Err(AppError::crypto(
            "当前 SQLite 未启用 SQLCipher，拒绝在明文模式下运行。",
        ));
    }

    // 触发一次真实读取，错误密钥在此处暴露。
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })?;

    // 外键约束、临时表内存化（避免明文临时文件落盘）、安全删除。
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA secure_delete = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )?;

    Ok(conn)
}

/// 构造 SQLCipher 原始密钥 PRAGMA 语句。
///
/// 使用 `x'<hex>'` 原始密钥语法，避免口令被二次 KDF；`action` 为 `key` 或 `rekey`。
fn pragma_key_sql(action: &str, db_key: &[u8; 32]) -> String {
    let hex = utils::hex_encode(db_key);
    format!("PRAGMA {action} = \"x'{hex}'\";")
}

fn apply_key(conn: &Connection, db_key: &[u8; 32]) -> AppResult<()> {
    conn.execute_batch(&pragma_key_sql("key", db_key))?;
    Ok(())
}

/// 将当前 SQLCipher 数据库原地换用新的原始密钥。
///
/// 用于“修改主密码”：数据库内容不变，只重加密页。执行前先 checkpoint WAL，
/// 避免 WAL 中仍残留以旧密钥加密的页。
pub fn rekey(conn: &Connection, new_db_key: &[u8; 32]) -> AppResult<()> {
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    conn.execute_batch(&pragma_key_sql("rekey", new_db_key))?;
    // 触发一次真实读取，确认新密钥确实可用。
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })
    .map_err(|_| AppError::crypto("数据库换密钥后验证失败，请恢复备份。"))?;
    Ok(())
}

/// 读取 `PRAGMA cipher_version`，普通 SQLite 返回 None。
pub fn cipher_version(conn: &Connection) -> Option<String> {
    conn.query_row("PRAGMA cipher_version", [], |row| row.get::<_, String>(0))
        .ok()
        .filter(|v| !v.trim().is_empty())
}

/// 在内存连接上探测 SQLCipher 版本（不接触任何数据文件，可在锁定状态下调用）。
pub fn probe_cipher_version() -> Option<String> {
    let conn = Connection::open_in_memory().ok()?;
    cipher_version(&conn)
}

/// 校验某个密钥能否打开指定数据库（用于备份恢复前的验证）。
pub fn can_open(path: &Path, db_key: &[u8; 32]) -> bool {
    match open_encrypted_readonly(path, db_key) {
        Ok(conn) => conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
                r.get::<_, i64>(0)
            })
            .is_ok(),
        Err(_) => false,
    }
}

fn open_encrypted_readonly(path: &Path, db_key: &[u8; 32]) -> AppResult<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    apply_key(&conn, db_key)?;
    Ok(conn)
}

/// 只读打开（用于预览、统计校验），同样执行 key。
pub fn open_readonly(path: &Path, db_key: &[u8; 32]) -> AppResult<Connection> {
    open_encrypted_readonly(path, db_key)
}
