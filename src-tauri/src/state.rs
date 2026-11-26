//! 应用运行时状态：数据库会话、密钥材料生命周期、自动锁定。
//!
//! 安全约束：
//! - 密钥只存在于 Rust 进程内存中，随 `Zeroizing` 在锁定时清零。
//! - 前端没有任何途径直接获取密钥或数据库连接。

use crate::errors::{AppError, AppResult};
use crate::security::DerivedKeys;
use crate::utils;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use zeroize::Zeroizing;

pub const META_FILE_NAME: &str = "meta.json";
pub const BACKUP_DIR_NAME: &str = "backups";

/// 非敏感元数据文件（仅保存盐与 KDF 参数，绝不含密码或密钥）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaFile {
    pub app: String,
    pub format_version: i64,
    pub kdf: String,
    pub kdf_params: KdfParams,
    pub salt: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KdfParams {
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
    pub output_len: usize,
}

struct Session {
    db: Option<Connection>,
    db_key: Option<Zeroizing<[u8; 32]>>,
    file_key: Option<Zeroizing<[u8; 32]>>,
    last_active_ms: i64,
}

impl Session {
    fn new() -> Self {
        Self {
            db: None,
            db_key: None,
            file_key: None,
            last_active_ms: 0,
        }
    }

    fn clear(&mut self) {
        // 先关闭连接，再清零密钥。
        self.db.take();
        self.db_key.take();
        self.file_key.take();
        self.last_active_ms = 0;
    }
}

pub struct AppState {
    data_dir: PathBuf,
    session: Mutex<Session>,
    idle_minutes: AtomicI64,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            session: Mutex::new(Session::new()),
            idle_minutes: AtomicI64::new(15),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join(crate::database::DB_FILE_NAME)
    }

    pub fn meta_path(&self) -> PathBuf {
        self.data_dir.join(META_FILE_NAME)
    }

    pub fn vault_dir(&self) -> PathBuf {
        self.data_dir.join(crate::services::file_service::VAULT_DIR_NAME)
    }

    pub fn default_backup_dir(&self) -> PathBuf {
        self.data_dir.join(BACKUP_DIR_NAME)
    }

    pub fn staging_root(&self) -> PathBuf {
        self.data_dir.join("staging")
    }

    pub fn ensure_layout(&self) -> AppResult<()> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(self.vault_dir())?;
        fs::create_dir_all(self.default_backup_dir())?;
        Ok(())
    }

    pub fn initialized(&self) -> bool {
        self.meta_path().is_file() && self.db_path().is_file()
    }

    pub fn read_meta(&self) -> AppResult<MetaFile> {
        let raw = fs::read_to_string(self.meta_path())
            .map_err(|_| AppError::not_initialized())?;
        serde_json::from_str(&raw)
            .map_err(|_| AppError::new("META_INVALID", "本地元数据文件损坏，无法解锁。"))
    }

    pub fn write_meta(&self, meta: &MetaFile) -> AppResult<()> {
        let raw = serde_json::to_vec_pretty(meta)?;
        let tmp = self.data_dir.join(".meta.json.tmp");
        fs::write(&tmp, raw)?;
        fs::rename(&tmp, self.meta_path())?;
        Ok(())
    }

    pub fn is_unlocked(&self) -> bool {
        self.session
            .lock()
            .map(|s| s.db.is_some())
            .unwrap_or(false)
    }

    pub fn unlock(&self, db: Connection, keys: DerivedKeys) -> AppResult<()> {
        let mut guard = self
            .session
            .lock()
            .map_err(|_| AppError::internal("会话状态异常。"))?;
        guard.clear();
        guard.db = Some(db);
        guard.db_key = Some(keys.db_key);
        guard.file_key = Some(keys.file_key);
        guard.last_active_ms = utils::now_ms();
        Ok(())
    }

    /// 修改主密码成功后，在保持现有数据库连接的前提下替换会话密钥。
    pub fn replace_keys(&self, keys: crate::security::DerivedKeys) -> AppResult<()> {
        let mut guard = self
            .session
            .lock()
            .map_err(|_| AppError::internal("会话状态异常。"))?;
        if guard.db.is_none() {
            return Err(AppError::db_locked());
        }
        guard.db_key = Some(keys.db_key);
        guard.file_key = Some(keys.file_key);
        guard.last_active_ms = utils::now_ms();
        Ok(())
    }

    pub fn lock(&self) {
        if let Ok(mut guard) = self.session.lock() {
            guard.clear();
        }
    }

    pub fn idle_minutes(&self) -> i64 {
        self.idle_minutes.load(Ordering::Relaxed)
    }

    pub fn set_idle_minutes(&self, minutes: i64) {
        self.idle_minutes.store(minutes.clamp(1, 240), Ordering::Relaxed);
    }

    fn idle_expired(session: &Session, idle_minutes: i64) -> bool {
        if session.db.is_none() {
            return false;
        }
        let now = utils::now_ms();
        now - session.last_active_ms > idle_minutes * 60_000
    }

    /// 若已超过自动锁定时间，则立即锁定；返回是否发生了锁定。
    pub fn enforce_idle_lock(&self) -> bool {
        let idle = self.idle_minutes();
        if let Ok(mut guard) = self.session.lock() {
            if Self::idle_expired(&guard, idle) {
                guard.clear();
                return true;
            }
        }
        false
    }

    /// 在已解锁状态下执行数据库操作，并刷新活跃时间。
    pub fn with_db<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let idle = self.idle_minutes();
        let mut guard = self
            .session
            .lock()
            .map_err(|_| AppError::internal("会话状态异常。"))?;
        if guard.db.is_none() {
            return Err(AppError::db_locked());
        }
        if Self::idle_expired(&guard, idle) {
            guard.clear();
            return Err(AppError::new(
                "SESSION_EXPIRED",
                "会话已因长时间无操作自动锁定，请重新输入主密码。",
            ));
        }
        guard.last_active_ms = utils::now_ms();
        let conn = guard.db.as_ref().ok_or_else(AppError::db_locked)?;
        f(conn)
    }

    /// 获取报告文件加密密钥的副本（离开作用域自动清零）。
    pub fn file_key(&self) -> AppResult<Zeroizing<[u8; 32]>> {
        let idle = self.idle_minutes();
        let guard = self
            .session
            .lock()
            .map_err(|_| AppError::internal("会话状态异常。"))?;
        if guard.db.is_none() {
            return Err(AppError::db_locked());
        }
        if Self::idle_expired(&guard, idle) {
            return Err(AppError::new(
                "SESSION_EXPIRED",
                "会话已因长时间无操作自动锁定，请重新输入主密码。",
            ));
        }
        guard
            .file_key
            .as_ref()
            .map(|k| Zeroizing::new(**k))
            .ok_or_else(AppError::db_locked)
    }

    /// 数据库密钥副本（仅备份/恢复流程内部使用）。
    pub fn db_key(&self) -> AppResult<Zeroizing<[u8; 32]>> {
        let guard = self
            .session
            .lock()
            .map_err(|_| AppError::internal("会话状态异常。"))?;
        guard
            .db_key
            .as_ref()
            .map(|k| Zeroizing::new(**k))
            .ok_or_else(AppError::db_locked)
    }
}
