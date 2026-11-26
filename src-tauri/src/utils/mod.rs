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

/// 报告检查类型（五类）：
/// - 检验报告：大量项目与参考值，适合自动解析入库（pdfplumber）；
/// - 医学影像：彩超 / CT / MRI 等影像报告，文字结论 + 附图；
/// - 功能检查：心电图等，波形图 + 诊断结论，指标难以自动提取；
/// - 病理诊断：镜下描述与免疫组化，文字长、术语多；
/// - 其他检查：不属于上述四类的兜底类型。
/// 所有写入路径只允许保存这五类。
pub const REPORT_TYPES: [&str; 5] = [
    "检验报告",
    "医学影像",
    "功能检查",
    "病理诊断",
    "其他检查",
];

/// 检查类型是否合法（导入时由用户选择，需严格校验，不做静默兜底）。
pub fn is_report_type(value: &str) -> bool {
    REPORT_TYPES.contains(&value.trim())
}

/// 校验失败时的类型提示文案（从枚举动态生成，避免与五类口径脱节）。
pub fn report_type_hint() -> String {
    format!("检查类型只能选择：{}。", REPORT_TYPES.join("、"))
}

/// 历史类型 → 五类规范类型的归一化（含历史空值，统一归为「检验报告」）。
///
/// 判定顺序：已是五类规范值直接原样返回；旧三类 / 上一轮四类口径精确映射；
/// 心电图等功能检查关键词优先于影像（心电图报告常含「检查」「影像学」等泛化词）；
/// 再按病理、影像关键词判断；其余归检验报告。
pub fn normalize_report_type(value: Option<&str>) -> &'static str {
    let text = value.unwrap_or("").trim();
    let lower = text.to_lowercase();
    // 已是五类规范值：原样返回，避免二次归一化打回默认值。
    if let Some(canonical) = REPORT_TYPES.iter().find(|t| **t == text) {
        return canonical;
    }
    // 历史口径精确映射：旧三类（v3）与上一轮四类（v5）。
    match text {
        "检验" | "数值类报告" => return "检验报告",
        "影像" | "图文描述类报告" => return "医学影像",
        "波形图类报告" => return "功能检查",
        "病理" | "病理图文报告" => return "病理诊断",
        _ => {}
    }
    let function = ["心电图", "ecg", "ekg", "动态心电", "脑电图", "肌电图", "肺功能"];
    let pathology = ["病理", "活检", "切片", "细胞学", "组织学", "免疫组化", "镜下"];
    let imaging = [
        "影像", "ct", "mri", "核磁", "x光", "x线", "放射", "胸片", "超声", "b超", "彩超",
        "钼靶", "造影", "pet", "骨密度",
    ];
    if function.iter().any(|k| lower.contains(k)) {
        "功能检查"
    } else if pathology.iter().any(|k| text.contains(k)) {
        "病理诊断"
    } else if imaging.iter().any(|k| lower.contains(k)) {
        "医学影像"
    } else {
        "检验报告"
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_report_type_keeps_all_canonical_types() {
        // 五类规范值必须原样保留（否则二次归一化会打回默认值）。
        for t in REPORT_TYPES {
            assert_eq!(normalize_report_type(Some(t)), t, "类型 {t} 不应被改写");
        }
    }

    #[test]
    fn normalize_report_type_maps_legacy_and_keywords() {
        // 旧三类（v3）
        assert_eq!(normalize_report_type(Some("检验")), "检验报告");
        assert_eq!(normalize_report_type(Some("影像")), "医学影像");
        assert_eq!(normalize_report_type(Some("病理")), "病理诊断");
        // 上一轮四类（v5）
        assert_eq!(normalize_report_type(Some("数值类报告")), "检验报告");
        assert_eq!(normalize_report_type(Some("图文描述类报告")), "医学影像");
        assert_eq!(normalize_report_type(Some("波形图类报告")), "功能检查");
        assert_eq!(normalize_report_type(Some("病理图文报告")), "病理诊断");
        // 关键词
        assert_eq!(normalize_report_type(Some("心电图检查")), "功能检查");
        assert_eq!(normalize_report_type(Some("胸部CT平扫")), "医学影像");
        assert_eq!(normalize_report_type(Some("胃镜活检病理")), "病理诊断");
        assert_eq!(normalize_report_type(None), "检验报告");
    }

    #[test]
    fn report_type_hint_lists_all_types() {
        let hint = report_type_hint();
        for t in REPORT_TYPES {
            assert!(hint.contains(t), "提示应包含 {t}");
        }
    }
}
