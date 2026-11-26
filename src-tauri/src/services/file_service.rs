//! 报告原始文件服务：导入校验、加密封装、受控解密与路径白名单校验。
//!
//! 磁盘上只允许存在密文（`HTF1` 容器），明文仅在内存中出现。

use crate::errors::{AppError, AppResult};
use crate::security;
use crate::utils;
use std::fs;
use std::path::{Path, PathBuf};

/// 单份报告文件大小上限（64 MiB），避免内存中解密超大文件。
pub const MAX_SOURCE_SIZE: u64 = 64 * 1024 * 1024;
pub const VAULT_DIR_NAME: &str = "vault";

pub fn ensure_dir(dir: &Path) -> AppResult<()> {
    if !dir.exists() {
        fs::create_dir_all(dir)?;
    }
    Ok(())
}

/// 依据扩展名与文件头魔数判定类型，只接受 PDF / JPG / PNG。
pub fn detect_file_type(path: &Path, head: &[u8]) -> AppResult<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let by_ext = match ext.as_str() {
        "pdf" => Some("pdf"),
        "jpg" | "jpeg" => Some("image"),
        "png" => Some("image"),
        _ => None,
    };
    let by_magic = if head.starts_with(b"%PDF") {
        Some("pdf")
    } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image")
    } else if head.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        Some("image")
    } else {
        None
    };
    match (by_ext, by_magic) {
        (Some(a), Some(b)) if a == b => Ok(a.to_string()),
        (_, Some(b)) => Ok(b.to_string()),
        (Some(_), None) => Err(AppError::validation(
            "文件内容与扩展名不匹配，已拒绝导入。",
        )),
        (None, None) => Err(AppError::unsupported(
            "仅支持 PDF、JPG、JPEG、PNG 格式的报告文件。",
        )),
    }
}

/// 读取用户选择的源文件（含大小与类型校验）。
pub fn read_source(path: &Path) -> AppResult<(Vec<u8>, String)> {
    let meta = fs::metadata(path)
        .map_err(|_| AppError::validation("无法访问所选文件，可能已被移动或没有读取权限。"))?;
    if !meta.is_file() {
        return Err(AppError::validation("所选路径不是文件。"));
    }
    if meta.len() == 0 {
        return Err(AppError::validation("所选文件内容为空。"));
    }
    if meta.len() > MAX_SOURCE_SIZE {
        return Err(AppError::validation(format!(
            "单个报告文件不能超过 {} MB。",
            MAX_SOURCE_SIZE / 1024 / 1024
        )));
    }
    let bytes = fs::read(path)?;
    let head_len = bytes.len().min(8);
    let file_type = detect_file_type(path, &bytes[..head_len])?;
    Ok((bytes, file_type))
}

/// 加密并写入 vault 目录，返回（相对文件名, 密文哈希）。
pub fn store_encrypted(
    vault: &Path,
    file_key: &[u8; 32],
    plain: &[u8],
) -> AppResult<(String, String)> {
    ensure_dir(vault)?;
    let cipher = security::encrypt_blob(file_key, plain, security::FILE_AAD)?;
    let rel_name = format!("{}.bin", utils::new_id());
    let target = vault.join(&rel_name);
    // 先写临时文件再原子改名，避免异常退出留下半截文件。
    let tmp = vault.join(format!(".{rel_name}.tmp"));
    fs::write(&tmp, &cipher)?;
    fs::rename(&tmp, &target)?;
    Ok((rel_name, utils::sha256_hex(&cipher)))
}

/// 校验 vault 内相对路径，阻止路径穿越与任意文件读取。
pub fn resolve_in_vault(vault: &Path, rel: &str) -> AppResult<PathBuf> {
    if rel.is_empty()
        || rel.contains('/')
        || rel.contains('\\')
        || rel.contains("..")
        || !rel.ends_with(".bin")
    {
        return Err(AppError::path_denied("非法的报告文件标识。"));
    }
    let candidate = vault.join(rel);
    let vault_canon = vault
        .canonicalize()
        .map_err(|_| AppError::path_denied("报告文件目录不可用。"))?;
    let parent_canon = candidate
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .ok_or_else(|| AppError::path_denied("报告文件路径不可用。"))?;
    if parent_canon != vault_canon {
        return Err(AppError::path_denied("报告文件路径越界，已拒绝访问。"));
    }
    Ok(candidate)
}

/// 读取并解密报告文件。
pub fn load_decrypted(vault: &Path, file_key: &[u8; 32], rel: &str) -> AppResult<Vec<u8>> {
    let path = resolve_in_vault(vault, rel)?;
    let cipher = fs::read(&path)
        .map_err(|_| AppError::not_found("加密报告文件缺失，可能已被移动或删除。"))?;
    security::decrypt_blob(file_key, &cipher, security::FILE_AAD)
}

pub fn remove(vault: &Path, rel: &str) -> AppResult<()> {
    if let Ok(path) = resolve_in_vault(vault, rel) {
        if path.exists() {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// 复制 vault 内全部密文文件到目标目录（备份用），返回文件数量。
pub fn copy_vault_to(vault: &Path, target: &Path) -> AppResult<i64> {
    ensure_dir(target)?;
    let mut count = 0i64;
    if !vault.exists() {
        return Ok(0);
    }
    for entry in fs::read_dir(vault)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.ends_with(".bin") {
            continue;
        }
        fs::copy(entry.path(), target.join(&name))?;
        count += 1;
    }
    Ok(count)
}

/// 把 vault 内全部报告密文用新文件密钥重新加密到暂存目录。
///
/// 原文件保持不变；调用方在数据库换密钥成功后再原子替换。
/// 返回已暂存的文件名列表。
pub fn reencrypt_vault_to(
    vault: &Path,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
    staging: &Path,
) -> AppResult<Vec<String>> {
    ensure_dir(staging)?;
    let mut names = Vec::new();
    if !vault.exists() {
        return Ok(names);
    }
    for entry in fs::read_dir(vault)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".bin") {
            continue;
        }
        let cipher = fs::read(entry.path())?;
        let plain = security::decrypt_blob(old_key, &cipher, security::FILE_AAD)
            .map_err(|_| {
                AppError::crypto(format!(
                    "加密报告文件 {name} 无法用当前密码解密，已中止修改密码。"
                ))
            })?;
        let reencrypted = security::encrypt_blob(new_key, &plain, security::FILE_AAD)?;
        let tmp = staging.join(format!(".{name}.tmp"));
        let target = staging.join(&name);
        fs::write(&tmp, &reencrypted)?;
        fs::rename(&tmp, &target)?;
        names.push(name);
    }
    Ok(names)
}
