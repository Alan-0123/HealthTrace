//! 本地 OCR 服务。
//!
//! 实现基于 Windows 系统内置的 OCR 引擎（`Windows.Media.Ocr`），完全离线运行，
//! 不发起任何网络请求，也不依赖额外安装的第三方服务。
//! 若系统未安装任何 OCR 语言包，则返回明确错误，由人工复核页兜底录入。

use crate::errors::AppResult;

/// 带坐标的 OCR 词，用于把列式表格输出重组为行式文本。
#[derive(Debug, Clone)]
pub struct OcrWordBox {
    pub x: f32,
    pub y: f32,
    pub text: String,
}

/// 当前 OCR 引擎标识（写入导入任务与候选数据，便于审计）。
pub fn engine_label() -> String {
    #[cfg(feature = "win-ocr")]
    {
        "windows-ocr".to_string()
    }
    #[cfg(not(feature = "win-ocr"))]
    {
        "manual".to_string()
    }
}

pub fn is_available() -> bool {
    #[cfg(feature = "win-ocr")]
    {
        win::engine_available()
    }
    #[cfg(not(feature = "win-ocr"))]
    {
        false
    }
}

/// 识别单张图片（JPEG/PNG 字节），返回按行拼接的文本。
pub fn recognize_image(bytes: &[u8]) -> AppResult<String> {
    #[cfg(feature = "win-ocr")]
    {
        win::recognize(bytes)
    }
    #[cfg(not(feature = "win-ocr"))]
    {
        let _ = bytes;
        Err(crate::errors::AppError::unsupported(
            "当前构建未启用本地 OCR 引擎，请在复核页手动录入检测项目。",
        ))
    }
}

/// 带坐标识别单张图片（用于表格按行重组）。
pub fn recognize_image_words(bytes: &[u8]) -> AppResult<Vec<OcrWordBox>> {
    #[cfg(feature = "win-ocr")]
    {
        win::recognize_words(bytes)
    }
    #[cfg(not(feature = "win-ocr"))]
    {
        let _ = bytes;
        Err(crate::errors::AppError::unsupported(
            "当前构建未启用本地 OCR 引擎。",
        ))
    }
}

/// 把带坐标的 OCR 词按 Y 坐标分组、按 X 排序，重组为表格行文本。
pub fn words_to_rows(words: &[OcrWordBox]) -> String {
    if words.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<&OcrWordBox> = words.iter().collect();
    sorted.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));

    let mut groups: Vec<(f32, Vec<&OcrWordBox>)> = Vec::new();
    const ROW_TOLERANCE: f32 = 20.0;
    for word in sorted {
        if let Some(group) = groups.iter_mut().find(|(y, _)| (word.y - *y).abs() <= ROW_TOLERANCE) {
            group.1.push(word);
        } else {
            groups.push((word.y, vec![word]));
        }
    }

    let mut rows: Vec<String> = Vec::new();
    for (_, mut group) in groups {
        group.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        let row = group
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if !row.trim().is_empty() {
            rows.push(row);
        }
    }
    rows.join("\n")
}

/// 批量识别（扫描版 PDF 的逐页内嵌图片），按表格行重组。
pub fn recognize_pages(pages: &[(i64, Vec<u8>)]) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    for (page_no, bytes) in pages {
        let text = match recognize_image_words(bytes) {
            Ok(words) => words_to_rows(&words),
            Err(_) => recognize_image(bytes).unwrap_or_default(),
        };
        if !text.trim().is_empty() {
            out.push((*page_no, text));
        }
    }
    out
}

#[cfg(feature = "win-ocr")]
mod win {
    use crate::errors::{AppError, AppResult};
    use std::io::Cursor;
    use crate::services::ocr_service::OcrWordBox;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::{OcrEngine, OcrResult};
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    pub fn engine_available() -> bool {
        OcrEngine::TryCreateFromUserProfileLanguages().is_ok()
    }

    /// 把图片规范化为不超过 OCR 引擎尺寸上限的 PNG（全程在内存，不落盘）。
    fn prepare_png(bytes: &[u8], max_dim: u32) -> AppResult<Vec<u8>> {
        let image = image::load_from_memory(bytes)
            .map_err(|e| AppError::new("OCR_ERROR", format!("图像解码失败：{e}")))?;
        let (width, height) = (image.width(), image.height());
        if width == 0 || height == 0 {
            return Err(AppError::new("OCR_ERROR", "图像尺寸无效。"));
        }
        let longest = width.max(height);
        // 表格小字在 1200px 宽时识别率偏低；在不超出引擎上限的前提下上采样到约 2400px。
        let scale = if longest > max_dim {
            max_dim as f32 / longest as f32
        } else if longest < 2400 {
            (2400.0 / longest as f32).min(2.5)
        } else {
            1.0
        };
        let prepared = if (scale - 1.0).abs() > 0.01 {
            image.resize(
                ((width as f32) * scale).round().max(1.0) as u32,
                ((height as f32) * scale).round().max(1.0) as u32,
                image::imageops::FilterType::Lanczos3,
            )
        } else {
            image
        };
        let mut out = Vec::new();
        prepared
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .map_err(|e| AppError::new("OCR_ERROR", format!("图像预处理失败：{e}")))?;
        Ok(out)
    }

    pub fn recognize(bytes: &[u8]) -> AppResult<String> {
        let result = unsafe { recognize_inner(bytes)? };
        let mut lines: Vec<String> = Vec::new();
        if let Ok(list) = result.Lines() {
            for line in list {
                if let Ok(text) = line.Text() {
                    lines.push(text.to_string());
                }
            }
        }
        if lines.is_empty() {
            if let Ok(text) = result.Text() {
                let value = text.to_string();
                if !value.trim().is_empty() {
                    return Ok(value);
                }
            }
        }
        Ok(lines.join("\n"))
    }

    pub fn recognize_words(bytes: &[u8]) -> AppResult<Vec<OcrWordBox>> {
        let result = unsafe { recognize_inner(bytes)? };
        let mut words = Vec::new();
        if let Ok(lines) = result.Lines() {
            for line in lines {
                if let Ok(items) = line.Words() {
                    for word in items {
                        if let (Ok(text), Ok(rect)) = (word.Text(), word.BoundingRect()) {
                            words.push(OcrWordBox {
                                x: rect.X,
                                y: rect.Y,
                                text: text.to_string(),
                            });
                        }
                    }
                }
            }
        }
        Ok(words)
    }

    unsafe fn recognize_inner(bytes: &[u8]) -> AppResult<OcrResult> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| {
            AppError::unsupported("系统未安装可用的 OCR 语言包，无法进行本地文字识别。")
        })?;

        let max_dim = OcrEngine::MaxImageDimension().unwrap_or(4096).max(64);
        let prepared = prepare_png(bytes, max_dim)?;

        let stream = InMemoryRandomAccessStream::new()
            .map_err(|e| AppError::new("OCR_ERROR", format!("创建内存流失败：{e}")))?;
        let writer = DataWriter::CreateDataWriter(&stream)
            .map_err(|e| AppError::new("OCR_ERROR", format!("创建数据写入器失败：{e}")))?;
        writer
            .WriteBytes(&prepared)
            .map_err(|e| AppError::new("OCR_ERROR", format!("写入图像数据失败：{e}")))?;
        writer
            .StoreAsync()
            .and_then(|op| op.join())
            .map_err(|e| AppError::new("OCR_ERROR", format!("图像写入失败：{e}")))?;
        writer
            .FlushAsync()
            .and_then(|op| op.join())
            .map_err(|e| AppError::new("OCR_ERROR", format!("图像写入刷新失败：{e}")))?;
        let _ = writer.DetachStream();
        stream
            .Seek(0)
            .map_err(|e| AppError::new("OCR_ERROR", format!("重置流位置失败：{e}")))?;

        let decoder = BitmapDecoder::CreateAsync(&stream)
            .and_then(|op| op.join())
            .map_err(|e| AppError::new("OCR_ERROR", format!("图像解码失败：{e}")))?;
        let bitmap = decoder
            .GetSoftwareBitmapAsync()
            .and_then(|op| op.join())
            .map_err(|e| AppError::new("OCR_ERROR", format!("位图转换失败：{e}")))?;

        let result = engine
            .RecognizeAsync(&bitmap)
            .and_then(|op| op.join())
            .map_err(|e| AppError::new("OCR_ERROR", format!("文字识别失败：{e}")))?;

        Ok(result)
    }
}
