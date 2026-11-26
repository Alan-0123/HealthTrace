//! 安全内核：主密码派生（Argon2id）、原始文件加密（AES-256-GCM）、密码强度校验。
//!
//! 设计要点：
//! 1. 主密码从不落盘，只保存公开的随机盐与 KDF 参数（`meta.json`）。
//! 2. 由 Argon2id 一次派生 64 字节，前 32 字节作为 SQLCipher 原始密钥，后 32 字节作为报告文件加密密钥。
//! 3. 所有密钥缓冲区使用 `Zeroizing`，离开作用域即清零。

use crate::errors::{AppError, AppResult};
use crate::utils;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

/// Argon2id 参数：64 MiB 内存、3 轮迭代、单通道，符合 OWASP 2024 建议区间。
pub const KDF_M_COST: u32 = 65_536;
pub const KDF_T_COST: u32 = 3;
pub const KDF_P_COST: u32 = 1;
pub const KDF_OUTPUT_LEN: usize = 64;
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
/// 加密文件容器魔数：HTF1 = HealthTrace File v1。
pub const FILE_MAGIC: &[u8; 4] = b"HTF1";
pub const FILE_AAD: &[u8] = b"healthtrace.report.file.v1";
pub const BACKUP_MAGIC: &[u8; 6] = b"HTBAK1";
pub const BACKUP_AAD: &[u8] = b"healthtrace.backup.container.v1";
pub const ENCRYPTION_VERSION: &str = "aes-256-gcm+v1";

/// 派生得到的双密钥材料。
pub struct DerivedKeys {
    pub db_key: Zeroizing<[u8; 32]>,
    pub file_key: Zeroizing<[u8; 32]>,
}

impl DerivedKeys {
    pub fn file_key_copy(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(*self.file_key)
    }
}

/// 主密码复杂度校验：长度必须为 8 位（不超过 8 位），且至少包含两类字符（字母 / 数字 / 符号）。
pub fn validate_password_strength(password: &str) -> AppResult<()> {
    let len = password.chars().count();
    if len > 8 {
        return Err(AppError::validation("主密码长度不能超过 8 位。"));
    }
    if len < 8 {
        return Err(AppError::validation("主密码必须为 8 位。"));
    }
    let has_letter = password.chars().any(|c| c.is_alphabetic());
    let has_digit = password.chars().any(|c| c.is_ascii_digit());
    let has_symbol = password.chars().any(|c| !c.is_alphanumeric());
    let classes = [has_letter, has_digit, has_symbol]
        .iter()
        .filter(|v| **v)
        .count();
    if classes < 2 {
        return Err(AppError::validation(
            "主密码需同时包含字母与数字（或符号）中的至少两类。",
        ));
    }
    if password.chars().all(|c| c.is_whitespace()) {
        return Err(AppError::validation("主密码不能全为空白字符。"));
    }
    Ok(())
}

/// 生成新的随机盐。
pub fn new_salt() -> Vec<u8> {
    utils::random_bytes(SALT_LEN)
}

/// 由主密码与盐派生数据库密钥与文件密钥。
pub fn derive_keys(password: &str, salt: &[u8]) -> AppResult<DerivedKeys> {
    if salt.len() != SALT_LEN {
        return Err(AppError::crypto("盐长度不符合预期。"));
    }
    let params = Params::new(
        KDF_M_COST,
        KDF_T_COST,
        KDF_P_COST,
        Some(KDF_OUTPUT_LEN),
    )
    .map_err(|e| AppError::crypto(format!("Argon2 参数非法：{e}")))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut material = Zeroizing::new([0u8; KDF_OUTPUT_LEN]);
    argon
        .hash_password_into(password.as_bytes(), salt, material.as_mut())
        .map_err(|e| AppError::crypto(format!("密钥派生失败：{e}")))?;

    let mut db_key = Zeroizing::new([0u8; 32]);
    let mut file_key = Zeroizing::new([0u8; 32]);
    db_key.copy_from_slice(&material[0..32]);
    file_key.copy_from_slice(&material[32..64]);
    Ok(DerivedKeys { db_key, file_key })
}

/// AES-256-GCM 加密：输出 `HTF1 || nonce(12) || ciphertext+tag`。
pub fn encrypt_blob(key: &[u8; 32], plain: &[u8], aad: &[u8]) -> AppResult<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| AppError::crypto("初始化加密器失败。"))?;
    let nonce_bytes = utils::random_bytes(NONCE_LEN);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, Payload { msg: plain, aad })
        .map_err(|_| AppError::crypto("数据加密失败。"))?;
    let mut out = Vec::with_capacity(4 + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(FILE_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// 解密 `HTF1 || nonce || ciphertext` 容器。
pub fn decrypt_blob(key: &[u8; 32], data: &[u8], aad: &[u8]) -> AppResult<Vec<u8>> {
    if data.len() < 4 + NONCE_LEN + 16 {
        return Err(AppError::crypto("加密数据长度不足，文件可能已损坏。"));
    }
    if &data[0..4] != FILE_MAGIC {
        return Err(AppError::crypto("文件不是有效的加密报告容器。"));
    }
    let nonce = Nonce::from_slice(&data[4..4 + NONCE_LEN]);
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| AppError::crypto("初始化解密器失败。"))?;
    let plain = cipher
        .decrypt(
            nonce,
            Payload {
                msg: &data[4 + NONCE_LEN..],
                aad,
            },
        )
        .map_err(|_| AppError::crypto("解密失败：密钥不匹配或数据被篡改。"))?;
    Ok(plain)
}

/// 备份容器加密：`HTBAK1 || nonce || ciphertext`（密文内部为归档流）。
pub fn encrypt_backup(key: &[u8; 32], plain: &[u8]) -> AppResult<Vec<u8>> {
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|_| AppError::crypto("初始化加密器失败。"))?;
    let nonce_bytes = utils::random_bytes(NONCE_LEN);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plain,
                aad: BACKUP_AAD,
            },
        )
        .map_err(|_| AppError::crypto("备份加密失败。"))?;
    let mut out = Vec::with_capacity(6 + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt_backup(key: &[u8; 32], data: &[u8]) -> AppResult<Vec<u8>> {
    if data.len() < 6 + NONCE_LEN + 16 {
        return Err(AppError::crypto("备份文件长度不足，可能已损坏。"));
    }
    if &data[0..6] != BACKUP_MAGIC {
        return Err(AppError::crypto("不是康迹备份文件（魔数不匹配）。"));
    }
    let nonce = Nonce::from_slice(&data[6..6 + NONCE_LEN]);
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|_| AppError::crypto("初始化解密器失败。"))?;
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &data[6 + NONCE_LEN..],
                aad: BACKUP_AAD,
            },
        )
        .map_err(|_| AppError::crypto("备份解密失败：主密码不匹配或备份被篡改。"))
}
