//! 通用工具：时间戳、ID、编码与路径辅助。

use crate::errors::{AppError, AppResult};
use base64::Engine;
use std::time::{SystemTime, UNIX_EPOCH};

/// 当前时间（毫秒时间戳，统一用于 created_at / updated_at）。
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 当前本地日期，格式 `YYYY-MM-DD`。
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// 当前本地时间，格式 `YYYY-MM-DD HH:mm:ss`。
pub fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn base64_encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn base64_decode(text: &str) -> AppResult<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(text.as_bytes())
        .map_err(|_| AppError::validation("Base64 数据格式不合法。"))
}

/// 密码学随机字节（使用操作系统 CSPRNG）。
pub fn random_bytes(len: usize) -> Vec<u8> {
    use rand::TryRngCore;
    let mut buf = vec![0u8; len];
    rand::rngs::OsRng
        .try_fill_bytes(&mut buf)
        .expect("操作系统随机数发生器不可用");
    buf
}

/// 报告检查类型：检验 / 影像 / 病理。所有写入路径只允许保存这三类。
pub const REPORT_TYPES: [&str; 3] = ["检验", "影像", "病理"];

/// 检查类型是否合法（导入时由用户选择，需严格校验，不做静默兜底）。
pub fn is_report_type(value: &str) -> bool {
    REPORT_TYPES.contains(&value.trim())
}

/// 历史自由文本类型 → 三类规范类型的归一化（含历史空值，统一归为「检验」）。
/// 影像类先按检查手段判断，病理类按取材/诊断方式判断，其余检验。
pub fn normalize_report_type(value: Option<&str>) -> &'static str {
    let text = value.unwrap_or("").trim();
    let lower = text.to_lowercase();
    let pathology = ["病理", "活检", "切片", "细胞学", "组织学"];
    let imaging = [
        "影像", "ct", "mri", "核磁", "x光", "x线", "放射", "胸片", "超声", "b超", "彩超",
        "钼靶", "造影", "pet", "骨密度",
    ];
    if pathology.iter().any(|k| text.contains(k)) {
        "病理"
    } else if imaging.iter().any(|k| lower.contains(k)) {
        "影像"
    } else {
        "检验"
    }
}

/// 校验 `YYYY-MM-DD` 日期字符串（允许为空，空表示未填写）。
pub fn is_valid_date(text: &str) -> bool {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
}

/// 检查日期校验：兼容历史 date-only 数据，同时支持 `YYYY-MM-DD HH:mm:ss`。
pub fn is_valid_exam_date(text: &str) -> bool {
    let value = text.trim();
    is_valid_date(value) || chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S").is_ok()
}

/// 清理用户输入字符串：去首尾空格，空串转 None。
pub fn clean_opt(value: Option<String>) -> Option<String> {
    value.and_then(|v| {
        let t = v.trim().to_string();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

/// 依据参考范围判定异常状态。
///
/// 返回 `normal` / `high` / `low` / `abnormal`（定性阳性）/ `unknown`。
/// 仅在报告给出参考范围时判定，绝不据此推断疾病。
pub fn classify_abnormal(
    value: Option<f64>,
    ref_min: Option<f64>,
    ref_max: Option<f64>,
    text: &str,
) -> String {
    if let Some(v) = value {
        if v.is_finite() {
            if let (Some(min), Some(max)) = (ref_min, ref_max) {
                if v < min {
                    return "low".into();
                }
                if v > max {
                    return "high".into();
                }
                return "normal".into();
            }
            if let Some(max) = ref_max {
                return if v > max { "high".into() } else { "normal".into() };
            }
            if let Some(min) = ref_min {
                return if v < min { "low".into() } else { "normal".into() };
            }
            return "unknown".into();
        }
    }
    let t = text.trim();
    if t.is_empty() {
        return "unknown".into();
    }
    let lower = t.to_lowercase();
    // 定性结果：阴性 / "-" 视为正常；阳性 / + / ± / 1+ 视为异常
    if lower == "-" || lower.contains("阴性") || lower == "negative" || lower.contains("negative") {
        return "normal".into();
    }
    if lower == "+" || lower == "++" || lower == "+++" || lower == "±" || lower == "+-"
        || lower.contains("阳性") || lower == "positive" || lower.contains("positive")
        || lower == "trace"
    {
        return "abnormal".into();
    }
    // 半定量 1+ / 2+ / 3+
    let bytes = lower.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_digit() && bytes[1..].iter().all(|b| *b == b'+') {
        return "abnormal".into();
    }
    "unknown".into()
}
