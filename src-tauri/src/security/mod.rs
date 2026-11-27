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
/// AES-GCM 认证标签长度。
pub const TAG_LEN: usize = 16;
/// 单个派生密钥长度（数据库密钥 / 文件密钥各 32 字节）。
pub const KEY_LEN: usize = 32;
/// 派生材料中数据库密钥的切片区间；文件密钥紧随其后。
pub const DB_KEY_RANGE: std::ops::Range<usize> = 0..KEY_LEN;
pub const FILE_KEY_RANGE: std::ops::Range<usize> = KEY_LEN..(KEY_LEN * 2);
/// 加密文件容器魔数：HTF1 = HealthTrace File v1。
pub const FILE_MAGIC: &[u8; 4] = b"HTF1";
pub const FILE_AAD: &[u8] = b"healthtrace.report.file.v1";
pub const BACKUP_MAGIC: &[u8; 6] = b"HTBAK1";
pub const BACKUP_AAD: &[u8] = b"healthtrace.backup.container.v1";
pub const ENCRYPTION_VERSION: &str = "aes-256-gcm+v1";

/// 加密容器格式描述：`magic || nonce || ciphertext+tag`。
///
/// 报告文件与备份容器结构完全同构，仅 magic 与 AAD 不同，
/// 因此统一由此描述驱动加解密，避免两份重复实现与散落的头长字面量。
pub struct ContainerSpec {
    /// 容器魔数（同时决定头部长度）。
    pub magic: &'static [u8],
    /// 附加认证数据，绑定用途防跨容器搬运。
    pub aad: &'static [u8],
    /// 用途名称，仅用于错误提示。
    pub purpose: &'static str,
}

impl ContainerSpec {
    /// 头部长度 = magic 长度 + nonce 长度。
    pub const fn header_len(&self) -> usize {
        self.magic.len() + NONCE_LEN
    }

    /// 最小合法长度 = 头部 + GCM 认证标签。
    pub const fn min_len(&self) -> usize {
        self.header_len() + TAG_LEN
    }
}

/// 报告文件容器（HTF1）。
pub const FILE_CONTAINER: ContainerSpec = ContainerSpec {
    magic: FILE_MAGIC,
    aad: FILE_AAD,
    purpose: "加密报告文件",
};

/// 备份容器（HTBAK1）。
pub const BACKUP_CONTAINER: ContainerSpec = ContainerSpec {
    magic: BACKUP_MAGIC,
    aad: BACKUP_AAD,
    purpose: "备份文件",
};

/// 派生得到的双密钥材料。
pub struct DerivedKeys {
    pub db_key: Zeroizing<[u8; KEY_LEN]>,
    pub file_key: Zeroizing<[u8; KEY_LEN]>,
}

impl DerivedKeys {
    pub fn file_key_copy(&self) -> Zeroizing<[u8; KEY_LEN]> {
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

/// KDF 展示文案：从 `KDF_*` 常量动态生成，避免与真实参数脱节。
pub fn kdf_label() -> String {
    format!(
        "argon2id · m={}MiB, t={}, p={}",
        KDF_M_COST / 1024,
        KDF_T_COST,
        KDF_P_COST
    )
}

/// 加密方案展示文案：库侧带真实 SQLCipher 版本，文件/备份侧用固定算法名。
pub fn encryption_label(cipher_version: Option<&str>) -> String {
    let db = match cipher_version.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => format!("SQLCipher {v}"),
        None => "SQLCipher".to_string(),
    };
    format!("{db}（库） + AES-256-GCM（文件/备份）")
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

    let mut db_key = Zeroizing::new([0u8; KEY_LEN]);
    let mut file_key = Zeroizing::new([0u8; KEY_LEN]);
    db_key.copy_from_slice(&material[DB_KEY_RANGE]);
    file_key.copy_from_slice(&material[FILE_KEY_RANGE]);
    Ok(DerivedKeys { db_key, file_key })
}

/// 通用容器加密：`spec.magic || nonce(12) || ciphertext+tag`。
pub fn seal(key: &[u8; KEY_LEN], plain: &[u8], spec: &ContainerSpec) -> AppResult<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| AppError::crypto("初始化加密器失败。"))?;
    let nonce_bytes = utils::random_bytes(NONCE_LEN);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plain,
                aad: spec.aad,
            },
        )
        .map_err(|_| AppError::crypto(format!("{}加密失败。", spec.purpose)))?;
    let mut out = Vec::with_capacity(spec.header_len() + ciphertext.len());
    out.extend_from_slice(spec.magic);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// 通用容器解密：校验长度与魔数后解密，失败提示按 spec 用途区分。
pub fn open(key: &[u8; KEY_LEN], data: &[u8], spec: &ContainerSpec) -> AppResult<Vec<u8>> {
    if data.len() < spec.min_len() {
        return Err(AppError::crypto(format!(
            "{}长度不足，文件可能已损坏。",
            spec.purpose
        )));
    }
    if !data.starts_with(spec.magic) {
        return Err(AppError::crypto(format!(
            "{}魔数不匹配，不是有效的加密容器。",
            spec.purpose
        )));
    }
    let magic_len = spec.magic.len();
    let nonce = Nonce::from_slice(&data[magic_len..magic_len + NONCE_LEN]);
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| AppError::crypto("初始化解密器失败。"))?;
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &data[spec.header_len()..],
                aad: spec.aad,
            },
        )
        .map_err(|_| {
            AppError::crypto(format!(
                "{}解密失败：密钥不匹配或数据被篡改。",
                spec.purpose
            ))
        })
}

/// 报告文件加密（`HTF1` 容器）。保留此名作为稳定对外接口。
pub fn encrypt_blob(key: &[u8; KEY_LEN], plain: &[u8], aad: &[u8]) -> AppResult<Vec<u8>> {
    // aad 由调用方传入；与 FILE_CONTAINER 一致时走统一实现，
    // 否则构造临时 spec 以保持旧调用方语义（如安全测试中的自定义 AAD）。
    if aad == FILE_AAD {
        return seal(key, plain, &FILE_CONTAINER);
    }
    let spec = ContainerSpec {
        magic: FILE_MAGIC,
        aad: FILE_AAD,
        purpose: "加密报告文件",
    };
    seal_with_aad(key, plain, &spec, aad)
}

/// 报告文件解密（`HTF1` 容器）。
pub fn decrypt_blob(key: &[u8; KEY_LEN], data: &[u8], aad: &[u8]) -> AppResult<Vec<u8>> {
    if aad == FILE_AAD {
        return open(key, data, &FILE_CONTAINER);
    }
    let spec = ContainerSpec {
        magic: FILE_MAGIC,
        aad: FILE_AAD,
        purpose: "加密报告文件",
    };
    open_with_aad(key, data, &spec, aad)
}

/// 备份容器加密（`HTBAK1`）。
pub fn encrypt_backup(key: &[u8; KEY_LEN], plain: &[u8]) -> AppResult<Vec<u8>> {
    seal(key, plain, &BACKUP_CONTAINER)
}

/// 备份容器解密（`HTBAK1`）。
pub fn decrypt_backup(key: &[u8; KEY_LEN], data: &[u8]) -> AppResult<Vec<u8>> {
    open(key, data, &BACKUP_CONTAINER)
}

/// 允许调用方覆盖 AAD 的加密（保留旧接口行为，供测试验证 AAD 不匹配场景）。
fn seal_with_aad(
    key: &[u8; KEY_LEN],
    plain: &[u8],
    spec: &ContainerSpec,
    aad: &[u8],
) -> AppResult<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| AppError::crypto("初始化加密器失败。"))?;
    let nonce_bytes = utils::random_bytes(NONCE_LEN);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, Payload { msg: plain, aad })
        .map_err(|_| AppError::crypto(format!("{}加密失败。", spec.purpose)))?;
    let mut out = Vec::with_capacity(spec.header_len() + ciphertext.len());
    out.extend_from_slice(spec.magic);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// 允许调用方覆盖 AAD 的解密。
fn open_with_aad(
    key: &[u8; KEY_LEN],
    data: &[u8],
    spec: &ContainerSpec,
    aad: &[u8],
) -> AppResult<Vec<u8>> {
    if data.len() < spec.min_len() {
        return Err(AppError::crypto(format!(
            "{}长度不足，文件可能已损坏。",
            spec.purpose
        )));
    }
    if !data.starts_with(spec.magic) {
        return Err(AppError::crypto(format!(
            "{}魔数不匹配，不是有效的加密容器。",
            spec.purpose
        )));
    }
    let magic_len = spec.magic.len();
    let nonce = Nonce::from_slice(&data[magic_len..magic_len + NONCE_LEN]);
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| AppError::crypto("初始化解密器失败。"))?;
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &data[spec.header_len()..],
                aad,
            },
        )
        .map_err(|_| {
            AppError::crypto(format!(
                "{}解密失败：密钥不匹配或数据被篡改。",
                spec.purpose
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> [u8; KEY_LEN] {
        let mut k = [0u8; KEY_LEN];
        for (i, b) in k.iter_mut().enumerate() {
            *b = i as u8;
        }
        k
    }

    /// 容器规格：头长与最小长度必须由 magic 长度推导，不能依赖字面量。
    #[test]
    fn container_spec_lengths_are_derived() {
        assert_eq!(FILE_CONTAINER.header_len(), 4 + NONCE_LEN);
        assert_eq!(FILE_CONTAINER.min_len(), 4 + NONCE_LEN + TAG_LEN);
        assert_eq!(BACKUP_CONTAINER.header_len(), 6 + NONCE_LEN);
        assert_eq!(BACKUP_CONTAINER.min_len(), 6 + NONCE_LEN + TAG_LEN);
    }

    /// 通用 seal/open 往返：文件容器与备份容器都必须能互解。
    #[test]
    fn seal_open_round_trip_for_both_containers() {
        let k = key();
        for spec in [&FILE_CONTAINER, &BACKUP_CONTAINER] {
            let plain = b"hello healthtrace";
            let sealed = seal(&k, plain, spec).unwrap();
            assert!(sealed.starts_with(spec.magic), "密文必须以 magic 开头");
            let opened = open(&k, &sealed, spec).unwrap();
            assert_eq!(opened, plain, "{} 往返必须一致", spec.purpose);
        }
    }

    /// 兼容性：旧接口与通用实现必须产出互相可解的结果。
    #[test]
    fn legacy_wrappers_are_interoperable_with_seal_open() {
        let k = key();
        let plain = b"legacy compatibility";

        // 旧接口加密 → 通用 open 解密
        let by_legacy = encrypt_blob(&k, plain, FILE_AAD).unwrap();
        assert_eq!(open(&k, &by_legacy, &FILE_CONTAINER).unwrap(), plain);

        // 通用 seal 加密 → 旧接口解密
        let by_seal = seal(&k, plain, &FILE_CONTAINER).unwrap();
        assert_eq!(decrypt_blob(&k, &by_seal, FILE_AAD).unwrap(), plain);

        // 备份同理
        let bak = encrypt_backup(&k, plain).unwrap();
        assert_eq!(open(&k, &bak, &BACKUP_CONTAINER).unwrap(), plain);
        let bak2 = seal(&k, plain, &BACKUP_CONTAINER).unwrap();
        assert_eq!(decrypt_backup(&k, &bak2).unwrap(), plain);
    }

    /// 边界：长度不足与 magic 错误必须被拒绝，且提示包含用途名。
    #[test]
    fn open_rejects_short_and_wrong_magic() {
        let k = key();
        let short = vec![0u8; FILE_CONTAINER.min_len() - 1];
        let err = open(&k, &short, &FILE_CONTAINER).unwrap_err();
        assert!(err.to_string().contains("长度不足"), "应提示长度不足");

        let mut wrong = seal(&k, b"x", &FILE_CONTAINER).unwrap();
        wrong[0] = b'X';
        let err = open(&k, &wrong, &FILE_CONTAINER).unwrap_err();
        assert!(err.to_string().contains("魔数"), "应提示魔数不匹配");
    }

    /// 跨容器搬运必须失败（AAD 绑定用途）。
    #[test]
    fn cross_container_reuse_is_rejected() {
        let k = key();
        let sealed = seal(&k, b"data", &FILE_CONTAINER).unwrap();
        // 用备份容器规则解文件容器密文：magic 不同，直接拒绝。
        assert!(open(&k, &sealed, &BACKUP_CONTAINER).is_err());
    }

    /// 展示文案必须随常量变化，且库版本来自真实探测值。
    #[test]
    fn labels_follow_constants_and_cipher_version() {
        let label = kdf_label();
        assert!(label.contains("argon2id"), "应包含算法名");
        assert!(!label.contains('{'), "不得残留格式占位符");
        assert!(label.contains(&format!("m={}MiB", KDF_M_COST / 1024)));
        assert!(label.contains(&format!("t={}", KDF_T_COST)));
        assert!(label.contains(&format!("p={}", KDF_P_COST)));

        assert!(encryption_label(Some("4.14.0 community")).contains("4.14.0"));
        assert!(encryption_label(None).starts_with("SQLCipher"));
        assert!(encryption_label(Some("  ")).contains("SQLCipher"));
    }

    /// 密钥切片：两把密钥必须不同且长度正确。
    #[test]
    fn derived_keys_are_distinct_and_sized() {
        let salt = new_salt();
        let keys = derive_keys("Abcd1234", &salt).unwrap();
        assert_eq!(keys.db_key.len(), KEY_LEN);
        assert_eq!(keys.file_key.len(), KEY_LEN);
        assert_ne!(*keys.db_key, *keys.file_key);
    }
}
