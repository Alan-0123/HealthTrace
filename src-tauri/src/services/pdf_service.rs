//! PDF 服务：文本层提取、页面计数与扫描页内嵌图片抽取。
//!
//! 说明：本模块不引入任何在线服务；纯 Rust 解析，离线运行。

use crate::errors::{AppError, AppResult};
use crate::models::PdfSidecarResult;
use lopdf::Object;
use regex::{Captures, Regex};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::OnceLock;
use tauri::AppHandle;
use tauri_plugin_shell::{process::CommandEvent, ShellExt};

#[derive(Debug, Clone)]
pub struct PdfContent {
    /// `text` = 可搜索文本 PDF；`scanned` = 图片扫描件（需 OCR）；`empty` = 未提取到内容
    pub kind: String,
    pub text: String,
    pub page_count: i64,
}

/// PDF 分流的唯一入口；测试直接锁定该规则，防止后续被“优化”成 OCR 兜底。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfRoute {
    /// 检测到文字层：只做文字解析，0 项也留给复核页。
    TextOnly,
    /// 完全无文字层：才允许 OCR。
    OcrOnly,
}

pub fn pdf_route(has_text_layer: bool) -> PdfRoute {
    if has_text_layer {
        PdfRoute::TextOnly
    } else {
        PdfRoute::OcrOnly
    }
}

fn is_han(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

/// 纯参考范围行（PDF 常把整列范围集中输出在项目行之前）。
fn is_ref_only(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty()
        && t.chars().count() <= 24
        && !t.chars().any(is_han)
        && (t.chars().any(|c| c.is_ascii_digit()) || t.starts_with('-'))
        && (t.contains('-') || t.contains('~') || t.contains('—') || t.contains('≤') || t.contains('≥'))
}

fn has_numeric_range(line: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"\d+(?:\.\d+)?\s*(?:-+|~|—|–|至|～)\s*\d+(?:\.\d+)?").expect("range regex")
    });
    re.is_match(line)
}

/// 拆出项目行末尾被 pdf-extract 错拼进来的参考范围（仅用于后文重排）。
fn split_trailing_range(line: &str) -> Option<(String, String)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"(?:\s|^)([-<≤≥]?\d+(?:\.\d+)?\s*(?:-+|~|—|–|至|～)\s*\d*(?:\.\d+)?\s*(?:/[A-Za-z^%]+)?)\s*(?:[↑↓▲▼])?$",
        )
        .expect("trailing range regex")
    });
    let caps = re.captures(line)?;
    let whole = caps.get(0)?;
    Some((
        line[..whole.start()].trim_end().to_string(),
        caps.get(1)?.as_str().trim().to_string(),
    ))
}

/// PDF 文本层的列间空格经常缺失（`WBC白细胞7.70`），解析器按空白分词会整行漏判。
/// 这里只在 PDF 路径补齐中英文/数字边界的空格，并把被换行拆开的一行拼接回来。
pub fn normalize_pdf_text(text: &str) -> String {
    static CJK_LEAD: OnceLock<Regex> = OnceLock::new();
    static LEAD_CJK: OnceLock<Regex> = OnceLock::new();
    static DIGIT_LETTER: OnceLock<Regex> = OnceLock::new();
    static CODE_DIGIT: OnceLock<Regex> = OnceLock::new();
    static CODE_TOKEN: OnceLock<Regex> = OnceLock::new();

    let code_token = CODE_TOKEN.get_or_init(|| {
        // 保护含数字的实验室代号（CD14-CD11b+、HbA1c、B12 等），
        // 避免下面的 digit_letter / code_digit 把它们拆散。
        Regex::new(r"[A-Za-z]{1,6}\d+(?:[-+]?[A-Za-z0-9]+)*\+?").expect("code token regex")
    });
    let mut protected: Vec<String> = Vec::new();

    let cjk_lead = CJK_LEAD.get_or_init(|| {
        Regex::new(r"([\p{Han}])([A-Za-z0-9(#])").expect("cjk lead regex")
    });
    let lead_cjk = LEAD_CJK.get_or_init(|| {
        // 含 '/'：A/G白球比 → A/G 白球比
        Regex::new(r"([A-Za-z0-9)#%/])([\p{Han}])").expect("lead cjk regex")
    });
    let digit_letter =
        DIGIT_LETTER.get_or_init(|| Regex::new(r"(\d)([A-Za-z])").expect("digit letter regex"));
    let code_digit =
        CODE_DIGIT.get_or_init(|| Regex::new(r"([A-Z]{2,6})(\d)").expect("code digit regex"));
    static CLOSE_DIGIT: OnceLock<Regex> = OnceLock::new();
    let close_digit =
        CLOSE_DIGIT.get_or_init(|| Regex::new(r"([)#%）])(\d)").expect("close digit regex"));

    let normalized = text.replace('\u{000c}', "\n");
    let normalized = code_token
        .replace_all(&normalized, |caps: &Captures| {
            protected.push(caps[0].to_string());
            format!("\u{0001}{}\u{0001}", protected.len() - 1)
        })
        .to_string();
    let normalized = cjk_lead.replace_all(&normalized, "$1 $2").to_string();
    let normalized = lead_cjk.replace_all(&normalized, "$1 $2").to_string();
    let normalized = digit_letter.replace_all(&normalized, "$1 $2").to_string();
    let normalized = code_digit.replace_all(&normalized, "$1 $2").to_string();
    let normalized = close_digit.replace_all(&normalized, "$1 $2").to_string();
    // 还原含数字的项目缩写，避免上一步把它们拆成两个 token。
    let normalized = normalized
        .replace("HbA1 c", "HbA1c")
        .replace("HBA 1C", "HBA1C")
        .replace("HBA 1 C", "HBA1C")
        .replace("HBA1 C", "HBA1C")
        .replace("A1 c", "A1c")
        .replace("B1 2", "B12");

    // 被 PDF 排版拆成两行的“项目名 / 结果”重新拼为一行。
    let mut lines: Vec<String> = Vec::new();
    for raw in normalized.lines() {
        let current = raw.trim();
        if current.is_empty() {
            continue;
        }
        let can_join = lines.last().is_some_and(|prev| {
            let p = prev.trim();
            !p.is_empty()
                && p.chars().any(is_han)
                && !p.chars().any(|c| c.is_ascii_digit())
                && current.chars().next().is_some_and(|c| c.is_ascii_digit())
                && !current.chars().any(is_han)
        });
        if can_join {
            let prev = lines.last_mut().expect("checked above");
            prev.push(' ');
            prev.push_str(current);
        } else {
            lines.push(current.to_string());
        }
    }
    let lines: Vec<String> = lines
        .into_iter()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();

    // pdf-extract 按绘制顺序输出，常把整列参考范围集中放在项目行之前；
    // 这里把“孤儿范围行”排队，补回后续没有范围的项目行，避免错配到上一行。
    let mut queued: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if is_ref_only(line) {
            queued.push(line.clone());
            continue;
        }
        let mut text = line.clone();
        let mut stripped = false;
        if i + 1 < lines.len() && is_ref_only(&lines[i + 1]) {
            if let Some((head, range)) = split_trailing_range(&text) {
                queued.insert(0, range);
                text = head;
                stripped = true;
            }
        }
        if !stripped && !queued.is_empty() && !has_numeric_range(&text) {
            text.push(' ');
            text.push_str(&queued.remove(0));
        }
        out.push(text);
    }
    let mut result = out.join("\n");
    for (index, token) in protected.iter().enumerate() {
        result = result.replace(&format!("\u{0001}{index}\u{0001}"), token);
    }
    result
}

/// 按页提取并归一化 PDF 文本层，保留真实页码（多页报告不再全部记为第 1 页）。
pub fn extract_text_pages(bytes: &[u8]) -> AppResult<Vec<(i64, String)>> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem_by_pages(bytes)
    }));
    match result {
        Ok(Ok(pages)) => Ok(pages
            .into_iter()
            .enumerate()
            .map(|(i, text)| ((i + 1) as i64, normalize_pdf_text(&text)))
            .collect()),
        Ok(Err(err)) => Err(AppError::new(
            "PDF_ERROR",
            format!("PDF 文本解析失败：{err}"),
        )),
        Err(_) => Err(AppError::new("PDF_ERROR", "PDF 解析异常，文件可能已损坏。")),
    }
}

/// 调用 pdfplumber sidecar 解析原生 PDF。
/// sidecar 自己也不做 OCR；这里只根据它返回的 hasTextLayer 做硬分流。
pub fn parse_with_pdfplumber(app: &AppHandle, path: &Path) -> AppResult<PdfSidecarResult> {
    let path_text = path.to_string_lossy().to_string();
    let command = app
        .shell()
        .sidecar("extract_pdf")
        .map_err(|e| AppError::internal(format!("无法启动 PDF 解析组件：{e}")))?;
    let (mut rx, _child) = command
        .args([path_text])
        .spawn()
        .map_err(|e| AppError::internal(format!("PDF 解析组件启动失败：{e}")))?;

    let output = tauri::async_runtime::block_on(async move {
        let mut stdout = String::new();
        let mut stderr = String::new();
        while let Some(event) = rx.recv().await {
            match event {
                CommandEvent::Stdout(bytes) => stdout.push_str(&String::from_utf8_lossy(&bytes)),
                CommandEvent::Stderr(bytes) => stderr.push_str(&String::from_utf8_lossy(&bytes)),
                CommandEvent::Error(message) => {
                    return Err(AppError::internal(format!("PDF 解析组件异常：{message}")));
                }
                CommandEvent::Terminated(payload) => {
                    if payload.code.unwrap_or(-1) != 0 {
                        return Err(AppError::internal(format!(
                            "PDF 解析组件退出异常：{}",
                            stderr.trim()
                        )));
                    }
                    break;
                }
                _ => {}
            }
        }
        Ok(stdout)
    })?;

    serde_json::from_str(&output)
        .map_err(|e| AppError::internal(format!("PDF 解析结果格式错误：{e}")))
}

/// 判断 PDF 是否包含可用文本层，并给出归一化后的全文。
pub fn analyze(bytes: &[u8]) -> AppResult<PdfContent> {
    if !bytes.starts_with(b"%PDF") {
        return Err(AppError::validation("文件不是有效的 PDF 文档。"));
    }
    let pages = extract_text_pages(bytes)?;
    let text = pages
        .iter()
        .map(|(_, t)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let compact_len = text.chars().filter(|c| !c.is_whitespace()).count();
    let kind = if compact_len >= 40 {
        "text"
    } else if compact_len > 0 {
        "sparse"
    } else {
        "scanned"
    };
    Ok(PdfContent {
        kind: kind.to_string(),
        text,
        page_count: if pages.is_empty() {
            page_count(bytes).unwrap_or(1)
        } else {
            pages.len() as i64
        },
    })
}

/// 重新解析 PDF 文本层（幂等，供复核页按页取文本使用）。
pub fn extract_text(bytes: &[u8]) -> AppResult<String> {
    // pdf-extract 对畸形 PDF 可能 panic，这里做隔离，避免整个应用崩溃。
    let result = catch_unwind(AssertUnwindSafe(|| pdf_extract::extract_text_from_mem(bytes)));
    match result {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(err)) => Err(AppError::new(
            "PDF_ERROR",
            format!("PDF 文本解析失败：{err}"),
        )),
        Err(_) => Err(AppError::new("PDF_ERROR", "PDF 解析异常，文件可能已损坏。")),
    }
}

pub fn page_count(bytes: &[u8]) -> AppResult<i64> {
    let doc = lopdf::Document::load_mem(bytes)
        .map_err(|e| AppError::new("PDF_ERROR", format!("PDF 结构解析失败：{e}")))?;
    Ok(doc.get_pages().len() as i64)
}

/// FlateDecode 原始位图 → JPEG：很多医院 PDF 扫描件并非 DCTDecode，此前会被整页漏识。
fn flate_image_to_jpeg(stream: &lopdf::Stream) -> Option<Vec<u8>> {
    use image::{ImageBuffer, RgbImage};

    let width = stream.dict.get(b"Width").ok()?.as_i64().ok()? as u32;
    let height = stream.dict.get(b"Height").ok()?.as_i64().ok()? as u32;
    let bits = stream
        .dict
        .get(b"BitsPerComponent")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(8);
    if bits != 8 || width < 200 || height < 200 || width > 8000 || height > 8000 {
        return None;
    }
    let colorspace = stream
        .dict
        .get(b"ColorSpace")
        .ok()?
        .as_name()
        .unwrap_or(b"DeviceRGB")
        .to_vec();
    let channels = match colorspace.as_slice() {
        b"DeviceGray" | b"G" => 1,
        b"DeviceRGB" | b"RGB" => 3,
        b"DeviceCMYK" | b"CMYK" => 4,
        _ => return None,
    };
    let raw = stream.decompressed_content().ok()?;
    let needed = (width as usize).saturating_mul(height as usize).saturating_mul(channels);
    if raw.len() < needed {
        return None;
    }
    let mut rgb = Vec::with_capacity((width as usize).saturating_mul(height as usize) * 3);
    match channels {
        1 => {
            for v in raw.iter().take(width as usize * height as usize) {
                rgb.extend_from_slice(&[*v, *v, *v]);
            }
        }
        3 => rgb.extend_from_slice(&raw[..needed]),
        4 => {
            for px in raw[..needed].chunks_exact(4) {
                let c = px[0] as u16;
                let m = px[1] as u16;
                let y = px[2] as u16;
                let k = px[3] as u16;
                rgb.extend_from_slice(&[
                    ((255 - c) * (255 - k) / 255) as u8,
                    ((255 - m) * (255 - k) / 255) as u8,
                    ((255 - y) * (255 - k) / 255) as u8,
                ]);
            }
        }
        _ => return None,
    }
    let image: RgbImage = ImageBuffer::from_raw(width, height, rgb)?;
    let mut jpeg = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90);
    encoder
        .encode_image(&image::DynamicImage::ImageRgb8(image))
        .ok()?;
    Some(jpeg)
}

/// 抽取扫描页内嵌图片（DCTDecode JPEG 直接取用；FlateDecode 原始位图转为 JPEG），用于本地 OCR。
/// 返回 (页码, JPEG 字节)。
pub fn extract_jpeg_streams(bytes: &[u8]) -> Vec<(i64, Vec<u8>)> {
    let mut out = Vec::new();
    let doc = match lopdf::Document::load_mem(bytes) {
        Ok(d) => d,
        Err(_) => return out,
    };
    for (page_no, page_id) in doc.get_pages() {
        let resources = match doc.get_page_resources(page_id) {
            Ok((Some(dict), _)) => dict.clone(),
            // PyMuPDF 等生成器把 Resources 直接写在 Page 字典里，未上报为 inherited。
            _ => {
                let page_dict = match doc.get_object(page_id).and_then(|o| o.as_dict()) {
                    Ok(d) => d.clone(),
                    Err(_) => continue,
                };
                let res = match page_dict.get(b"Resources") {
                    Ok(Object::Dictionary(d)) => d.clone(),
                    Ok(Object::Reference(id)) => match doc.get_object(*id).and_then(|o| o.as_dict()) {
                        Ok(d) => d.clone(),
                        Err(_) => continue,
                    },
                    _ => continue,
                };
                res
            }
        };
        let xobjects = match resources
            .get(b"XObject")
            .ok()
            .and_then(|o| o.as_dict().ok())
        {
            Some(d) => d.clone(),
            None => continue,
        };
        for (_, value) in xobjects.iter() {
            // 部分生成器（如 PyMuPDF）把图片流直接写进资源字典，而非对象引用。
            let stream = match value.as_reference() {
                Ok(id) => doc.get_object(id).and_then(|o| o.as_stream()),
                Err(_) => value.as_stream(),
            };
            let stream = match stream {
                Ok(s) => s,
                Err(_) => continue,
            };
            let subtype = stream
                .dict
                .get(b"Subtype")
                .and_then(|o| o.as_name())
                .unwrap_or(b"");
            if subtype != b"Image" {
                continue;
            }
            let filters: Vec<Vec<u8>> = match stream.dict.get(b"Filter") {
                Ok(Object::Name(name)) => vec![name.clone()],
                Ok(Object::Array(items)) => items
                    .iter()
                    .filter_map(|o| o.as_name().ok().map(|n| n.to_vec()))
                    .collect(),
                _ => Vec::new(),
            };
            let jpeg = if filters.iter().any(|f| f == b"DCTDecode") && !stream.content.is_empty() {
                Some(stream.content.clone())
            } else if filters.iter().any(|f| f == b"FlateDecode") {
                flate_image_to_jpeg(stream)
            } else {
                None
            };
            if let Some(bytes) = jpeg {
                out.push((page_no as i64, bytes));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_cbc_report_keeps_rdw_items_and_skips_instrument_header() {
        let raw = include_str!("../../../tests/fixtures/blood_routine_pdfplumber.txt");
        let parsed = parse_report(&normalize_pdf_text(raw), 1, &[]);
        assert_eq!(parsed.items.len(), 26);
        assert!(parsed
            .items
            .iter()
            .any(|i| i.code.as_deref() == Some("RDW-SD") && i.result_text == "44"));
        assert!(parsed
            .items
            .iter()
            .any(|i| i.code.as_deref() == Some("RDW-CV") && i.result_text == "12.3"));
        assert!(!parsed.items.iter().any(|i| i.code.as_deref() == Some("XN")));
    }

    #[test]
    fn native_urine_report_text_parses_all_items() {
        let raw = include_str!("../../../tests/fixtures/urine_routine_pdfplumber.txt");
        let parsed = parse_report(&normalize_pdf_text(raw), 1, &[]);
        assert_eq!(parsed.items.len(), 25);
    }

    /// 真实流式报告：归一化不得拆散 CD 代号，8 项必须全部进入候选。
    #[test]
    fn native_flow_cytometry_text_parses_all_items() {
        let raw = include_str!("../../../tests/fixtures/flow_cytometry_pdfplumber.txt");
        let parsed = parse_report(&normalize_pdf_text(raw), 1, &[]);
        assert_eq!(parsed.items.len(), 8);
        assert_eq!(parsed.items[0].code.as_deref(), Some("CD14-CD11b+"));
        assert_eq!(parsed.items[7].code.as_deref(), Some("LY"));
    }

    /// NK 细胞杀伤活性报告：12 项都应能解析，代号以 CD3+/NK+/NKT+ 开头。
    #[test]
    fn native_nk_activity_text_parses_all_items() {
        let raw = include_str!("../../../tests/fixtures/nk_activity_pdfplumber.txt");
        let normalized = normalize_pdf_text(raw);
        let parsed = parse_report(&normalized, 1, &[]);
        assert_eq!(
            parsed.items.len(),
            12,
            "{:?}",
            parsed
                .items
                .iter()
                .map(|i| (i.code.as_deref(), i.name.as_str(), i.result_text.as_str()))
                .collect::<Vec<_>>()
        );
        assert_eq!(parsed.items[0].code.as_deref(), Some("CD3+"));
        assert_eq!(parsed.items[4].code.as_deref(), Some("NK+"));
    }

    /// PTH 报告：异常箭头在结果前（PTH 甲状旁腺素 ↑ 122.6 12--88pg/mL）。
    #[test]
    fn native_pth_text_parses_leading_arrow_result() {
        let raw = include_str!("../../../tests/fixtures/pth_pdfplumber.txt");
        let parsed = parse_report(&normalize_pdf_text(raw), 1, &[]);
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].code.as_deref(), Some("PTH"));
        assert_eq!(parsed.items[0].name, "甲状旁腺素");
        assert_eq!(parsed.items[0].result_text, "122.6");
        assert_eq!(parsed.items[0].abnormal_status, "high");
    }

    #[test]
    fn native_text_without_items_stays_empty_for_review() {
        let parsed = parse_report(
            "This is a native text PDF without any lab items.",
            1,
            &[],
        );
        assert!(parsed.items.is_empty());
    }

    #[test]
    fn scanned_fixture_exposes_embedded_jpeg_for_ocr() {
        let bytes = include_bytes!("../../../tests/fixtures/scanned_no_text.pdf");
        assert!(!extract_jpeg_streams(bytes).is_empty());
    }

    #[test]
    fn pdf_route_never_falls_back_to_ocr_for_text_layer() {
        assert_eq!(pdf_route(true), PdfRoute::TextOnly);
        assert_eq!(pdf_route(false), PdfRoute::OcrOnly);
    }

    use super::{
        extract_jpeg_streams, is_ref_only, normalize_pdf_text, pdf_route, split_trailing_range,
        PdfRoute,
    };
    use crate::services::parser::parse_report;

    #[test]
    fn strips_trailing_orphan_range() {
        let (head, range) = split_trailing_range("NIT 亚硝酸盐 - 0--5 /HPF").expect("range");
        assert_eq!(head, "NIT 亚硝酸盐 -");
        assert_eq!(range, "0--5 /HPF");
    }

    #[test]
    fn moves_orphan_range_to_next_item() {
        assert!(is_ref_only("0--25 /ul"), "ref line should be orphan");
        let text = normalize_pdf_text("NIT 亚硝酸盐 - 0--5 /HPF\n0--25 /ul\nWBC-M 白细胞 82.62");
        assert!(text.contains("NIT 亚硝酸盐 -"), "{text}");
        assert!(!text.contains("NIT 亚硝酸盐 - 0--5"), "{text}");
        assert!(text.contains("WBC-M 白细胞 82.62 0--5 /HPF"), "{text}");
    }

    #[test]
    fn pdf_text_restores_column_spaces() {
        let raw = "WBC白细胞7.70 3.5-9.5\n谷丙转氨酶(ALT)56U/L9-50";
        let text = normalize_pdf_text(raw);
        assert!(text.contains("WBC 白细胞 7.70"), "{text}");
        assert!(text.contains("谷丙转氨酶 (ALT) 56 U/L"), "{text}");
    }

    #[test]
    fn pdf_text_keeps_abbreviations_with_digits() {
        let text = normalize_pdf_text("糖化血红蛋白(HBA1C)6.5 维生素B12 200");
        assert!(text.contains("HBA1C"), "{text}");
        assert!(text.contains("B12"), "{text}");
    }

    #[test]
    fn pdf_items_with_color_and_parenthesized_code_are_parsed() {
        let raw = normalize_pdf_text("COL 颜色 浅黄色\nWBC(UF) 白细胞计数 459.0\nWBC-M 白细胞（高倍视野）82.62");
        let parsed = parse_report(&raw, 1, &[]);
        assert_eq!(parsed.items.len(), 3, "{:?}", parsed.items);
        assert!(parsed.items.iter().any(|i| i.code.as_deref() == Some("COL")));
        assert!(parsed.items.iter().any(|i| i.code.as_deref() == Some("WBC(UF)")));
        assert!(parsed.items.iter().any(|i| i.code.as_deref() == Some("WBC-M")));
    }

    #[test]
    fn pdf_text_joins_wrapped_item_and_result() {
        let text = normalize_pdf_text("白细胞计数\n7.70 3.5-9.5");
        assert!(text.contains("白细胞计数 7.70"), "{text}");
    }
}
