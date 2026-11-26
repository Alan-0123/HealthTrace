//! 统一错误类型：所有 Tauri 命令都返回 `AppResult<T>`，前端依据 `code` 做分支处理。

use serde::Serialize;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }

    pub fn db_locked() -> Self {
        Self::new("DB_LOCKED", "数据库尚未解锁，请先输入主密码解锁。")
    }

    pub fn wrong_password() -> Self {
        Self::new("WRONG_PASSWORD", "主密码错误，无法解密数据库。")
    }

    pub fn not_initialized() -> Self {
        Self::new("DB_NOT_INITIALIZED", "尚未创建本地加密数据库，请先完成初始化。")
    }

    pub fn already_initialized() -> Self {
        Self::new("ALREADY_INITIALIZED", "本地数据库已初始化，请直接解锁。")
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new("VALIDATION_ERROR", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("NOT_FOUND", message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new("CONFLICT", message)
    }

    pub fn path_denied(message: impl Into<String>) -> Self {
        Self::new("PATH_DENIED", message)
    }

    pub fn crypto(message: impl Into<String>) -> Self {
        Self::new("CRYPTO_ERROR", message)
    }

    pub fn io_err(message: impl Into<String>) -> Self {
        Self::new("IO_ERROR", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("INTERNAL_ERROR", message)
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new("UNSUPPORTED", message)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        let text = err.to_string();
        let lowered = text.to_lowercase();
        // SQLCipher 使用错误密钥打开数据库时，SQLite 层报 NOTADB。
        if lowered.contains("not a database") || lowered.contains("file is encrypted") {
            return AppError::wrong_password();
        }
        if lowered.contains("database is locked") {
            return AppError::new("DB_BUSY", "数据库正忙，请稍后重试。");
        }
        AppError::new("DB_ERROR", format!("数据库操作失败：{text}"))
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::new("IO_ERROR", format!("文件读写失败：{err}"))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        AppError::new("INTERNAL_ERROR", format!("数据序列化失败：{err}"))
    }
}

impl From<argon2::password_hash::Error> for AppError {
    fn from(err: argon2::password_hash::Error) -> Self {
        AppError::new("CRYPTO_ERROR", format!("密钥派生失败：{err}"))
    }
}
