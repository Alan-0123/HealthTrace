//! 检测报告文本解析：把 PDF 文本层 / OCR 文本转换为结构化候选项目。
//!
//! 支持两类常见版式（已用真实血常规、尿常规报告样例验证）：
//! 1. 中文名在前 + 可选英文缩写：`谷丙转氨酶(ALT) 56 U/L 9-50`
//! 2. 代号在前 + 中文名 + 结果 + 参考范围（单位并入参考范围）：
//!    `WBC 白细胞 7.70 3.5—9.5 10^9/L`、`%NEUT 中性粒细胞百分比 75.3 40—75 % ↑`
//! 定性结果（- / ± / + / 黄色 / 清亮）与异常箭头（↑/↓）均能识别。
//! 解析结果永远只写入候选表，必须经人工复核确认后才会进入正式结果表。

use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct ParsedItem {
    pub name: String,
    pub code: Option<String>,
    pub result_text: String,
    pub unit: Option<String>,
    pub ref_min: Option<f64>,
    pub ref_max: Option<f64>,
    pub ref_text: Option<String>,
    /// 由报告参考范围或异常箭头判定的状态；写入候选表时优先采用。
    pub abnormal_status: String,
    pub confidence: f64,
    pub page_no: i64,
    pub raw: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedReport {
    pub hospital: Option<String>,
    pub report_type: Option<String>,
    pub exam_date: Option<String>,
    pub items: Vec<ParsedItem>,
}

fn range_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // 兼容 50%-70%ofPBMC：第一个数字后允许紧跟 %，范围符后再允许一个 %。
        Regex::new(r"(\d+(?:\.\d+)?)\s*%?\s*(?:-|~|—|–|至|～|-+)\s*%?\s*(\d+(?:\.\d+)?)")
            .expect("range regex")
    })
}

fn upper_bound_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:≤|<|＜|不超过)\s*(\d+(?:\.\d+)?)").expect("upper regex"))
}

/// 均值 ± 标准差形式的参考描述（如 91.3± 8.5%of Neu）。
/// 不作为数值上下界参与异常判定，只保留原文供展示。
fn mean_sd_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d+(?:\.\d+)?\s*±\s*\d+(?:\.\d+)?").expect("mean-sd regex"))
}

fn lower_bound_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:≥|>|＞|不低于)\s*(\d+(?:\.\d+)?)").expect("lower regex"))
}

fn date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(\d{4})\s*[-/年.]\s*(\d{1,2})\s*[-/月.]\s*(\d{1,2})").expect("date regex")
    })
}

/// 日期 + 可选时分秒；OCR 会把冒号识别为全角或半角，两者都兼容。
fn exam_datetime_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(\d{4})\s*[-/年.]\s*(\d{1,2})\s*[-/月.]\s*(\d{1,2})\s*(?:日)?(?:\s*(\d{1,2})\s*[:：]\s*(\d{1,2})(?:\s*[:：]\s*(\d{1,2}))?)?",
        )
        .expect("exam datetime regex")
    })
}

fn parse_exam_datetime(line: &str) -> Option<String> {
    let caps = exam_datetime_re().captures(line)?;
    let y = caps.get(1)?.as_str().parse::<i32>().ok()?;
    let mth = caps.get(2)?.as_str().parse::<u32>().ok()?;
    let d = caps.get(3)?.as_str().parse::<u32>().ok()?;
    if !(1990..=2100).contains(&y) || !(1..=12).contains(&mth) || !(1..=31).contains(&d) {
        return None;
    }
    let hour = caps
        .get(4)
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(0);
    let minute = caps
        .get(5)
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(0);
    let second = caps
        .get(6)
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(0);
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(format!("{y:04}-{mth:02}-{d:02} {hour:02}:{minute:02}:{second:02}"))
}

/// 常见检验单位（按长度降序匹配，避免 "L" 抢先命中）。
const UNITS: &[&str] = &[
    "10^9/L", "10^12/L", "×10^9/L", "×10^12/L", "10^9/l", "10^12/l", "mmol/L", "μmol/L",
    "umol/L", "μmol/l", "umol/l", "mg/dL", "mg/L", "g/L", "g/dL", "U/L", "u/L", "IU/L", "IU/mL",
    "ng/mL", "pg/mL", "mIU/L", "μIU/mL", "mmHg", "kg/m2", "kg/m²", "mS/cm", "ms/cm", "/HPF",
    "/ul", "/uL", "fL", "pg", "s", "%", "秒",
];

fn is_cjkish(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
        || matches!(ch, '(' | ')' | ':' | '：' | ',' | '.' | '、' | '%' | '/' | '#')
}

fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let mapped = match ch {
            '\u{3000}' => ' ',
            '０'..='９' => char::from_u32(ch as u32 - 0xFF10 + '0' as u32).unwrap_or(ch),
            'Ａ'..='Ｚ' => char::from_u32(ch as u32 - 0xFF21 + 'A' as u32).unwrap_or(ch),
            'ａ'..='ｚ' => char::from_u32(ch as u32 - 0xFF41 + 'a' as u32).unwrap_or(ch),
            '．' => '.',
            '－' | '—' | '–' | '一' | '“' | '”' | '、' => '-',
            '·' | '。' => '^',
            '％' => '%',
            '／' => '/',
            '，' => '.',
            '（' => '(',
            '）' => ')',
            '\u{00A0}' | '\u{2007}' => ' ',
            other => other,
        };
        out.push(mapped);
    }

    // Windows OCR 常把中文逐字分词（"白 细 胞"），此处折叠 CJK 之间的空格。
    let chars: Vec<char> = out.chars().collect();
    let mut collapsed = String::with_capacity(out.len());
    for i in 0..chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() && i > 0 && i + 1 < chars.len() {
            // 仅折叠“单字中文”之间的空格（OCR 把“白细胞”识别为“白 细 胞”），
            // 不折叠“颜色 黄色”这类名称与结果之间的空格。
            let prev_single = is_cjkish(chars[i - 1])
                && (i < 2 || !is_cjkish(chars[i - 2]));
            let next_single = is_cjkish(chars[i + 1])
                && (i + 2 >= chars.len() || !is_cjkish(chars[i + 2]));
            if prev_single && next_single {
                continue;
            }
        }
        collapsed.push(ch);
    }
    collapsed
}

/// 修复 Windows OCR 对表格小字的常见误识（单位、缩写、半角数字）。
fn fix_ocr_artifacts(text: &str) -> String {
    static UNIT9: OnceLock<Regex> = OnceLock::new();
    static UNIT12: OnceLock<Regex> = OnceLock::new();
    static UNIT9_PLAIN: OnceLock<Regex> = OnceLock::new();
    static UNIT12_PLAIN: OnceLock<Regex> = OnceLock::new();
    static XTAL: OnceLock<Regex> = OnceLock::new();
    static DEC_TRAIL: OnceLock<Regex> = OnceLock::new();
    static DEC_LEAD: OnceLock<Regex> = OnceLock::new();
    static DIGIT_GAP: OnceLock<Regex> = OnceLock::new();
    static GREEK_HYPHEN: OnceLock<Regex> = OnceLock::new();
    static GREEK_SPACE: OnceLock<Regex> = OnceLock::new();

    let greek_hyphen = GREEK_HYPHEN.get_or_init(|| {
        Regex::new(r"([A-Za-z][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)\s*-\s*([α-ωΑ-Ω])")
            .expect("greek hyphen")
    });
    let greek_space = GREEK_SPACE.get_or_init(|| {
        Regex::new(r"([A-Za-z][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)\s+([α-ωΑ-Ω])")
            .expect("greek space")
    });
    let unit9 = UNIT9.get_or_init(|| Regex::new(r"(?i)10\s*\^\s*9\s*/\s*l").expect("unit9"));
    let unit12 = UNIT12.get_or_init(|| Regex::new(r"(?i)10\s*\^\s*12\s*/\s*l").expect("unit12"));
    let unit9p = UNIT9_PLAIN.get_or_init(|| Regex::new(r"(?i)10\s+9\s*/\s*l").expect("unit9p"));
    let unit12p = UNIT12_PLAIN.get_or_init(|| Regex::new(r"(?i)10\s+12\s*/\s*l").expect("unit12p"));
    let xtal = XTAL.get_or_init(|| Regex::new(r"(?i)X\s*[.,']\s*TAL").expect("xtal"));
    let dec_trail = DEC_TRAIL.get_or_init(|| Regex::new(r"(\d)\s+(\d+)\s+\.\s+").expect("dec trail"));
    let dec_lead = DEC_LEAD.get_or_init(|| Regex::new(r"(\d)\s+\.\s+(\d+)").expect("dec lead"));
    let digit_gap = DIGIT_GAP.get_or_init(|| Regex::new(r"(\d)\s+(\d)").expect("digit gap"));

    let mut out = text.to_string();
    // 先还原单位（避免数字碎片合并破坏 10 9/L 结构）
    out = out.replace("1 俨 9 / L", "10^9/L").replace("1 俨 9 / l", "10^9/L");
    out = out.replace("俨", "^");
    out = unit12.replace_all(&out, "10^12/L").to_string();
    out = unit9.replace_all(&out, "10^9/L").to_string();
    out = unit12p.replace_all(&out, "10^12/L").to_string();
    out = unit9p.replace_all(&out, "10^9/L").to_string();

    // OCR 把小数点识别成独立词，先按 x 顺序还原小数，再合并相邻数字碎片。
    out = dec_trail.replace_all(&out, "$1.$2").to_string();
    out = dec_lead.replace_all(&out, "$1.$2").to_string();
    let _ = digit_gap; // 保留声明但不对相邻数字做合并，避免把不同列的数值粘连。
    out = xtal.replace_all(&out, "X'TAL").to_string();
    out = out.replace("刀 伊 F", "/HPF").replace("刀伊F", "/HPF");
    out = out.replace("100M 旧 C", "/100WBC").replace("100M旧C", "/100WBC");
    out = out.replace("l. 016", "1.016").replace("l.016", "1.016");
    // 细胞因子代号：IFN- α / IFN -γ / IL-1 β / TNF- α → IFN-α / IFN-γ / IL-1β / TNF-α
    out = greek_hyphen.replace_all(&out, "$1-$2").to_string();
    out = greek_space.replace_all(&out, "$1$2").to_string();
    out
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// 是否像“结果数值”：必须以数字/符号开头且能解析出数值。
/// 不能只用 parse_number 判断，因为 `CD14-CD11b+` 这类代号会被截出 `14`。
fn is_numeric_result_token(token: &str) -> bool {
    let starts_numeric = token
        .trim()
        .chars()
        .next()
        .map(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        .unwrap_or(false);
    starts_numeric && parse_number(token).is_some()
}

/// 希腊字母（细胞因子常用 α/β/γ，PDF 与 OCR 都可能拆成独立词）。
fn is_greek_letter(ch: char) -> bool {
    matches!(ch, 'α'..='ω' | 'Α'..='Ω')
}

/// 代号/缩写合法字符：字母数字、希腊字母以及 `# % - . ' _ +`
/// （覆盖 #NEUT、%NEUT、NRBC#、X'TAL、Cond.、RDW-SD、CD14-CD11b+、IFN-α、IL-1β）。
fn is_code_token(token: &str) -> bool {
    let t = token.trim();
    if t.is_empty() || t.chars().count() > 16 {
        return false;
    }
    // 纯数字/小数是结果值，不是缩写（避免把 “56” 误判为尾随代号）
    if t.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    if !t
        .chars()
        .next()
        .map(|c| c.is_ascii_alphanumeric() || c == '#' || c == '%' || is_greek_letter(c))
        .unwrap_or(false)
    {
        return false;
    }
    t.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || is_greek_letter(c)
            || matches!(c, '#' | '%' | '-' | '.' | '\'' | '_' | '(' | ')' | '+')
    })
}

/// 定性结果判定（尿常规干化学、外观等）。
fn is_qualitative(token: &str) -> bool {
    let t = token.trim();
    if t.is_empty() {
        return false;
    }
    if matches!(
        t,
        "黄色" | "浅黄色" | "深黄色" | "淡黄色" | "黄褐色" | "无色" | "清亮" | "阴性"
            | "阳性" | "弱阳性" | "正常" | "未见异常" | "大量" | "少量"
    ) {
        return true;
    }
    if matches!(t, "-" | "+" | "++" | "+++" | "±" | "+-" | "-/+" | "+/-" | "trace") {
        return true;
    }
    if t.starts_with("阴性") || t.starts_with("阳性") || t.starts_with("弱阳性") {
        return true;
    }
    // 形如 "1+"、"2+"、"3+" 的半定量
    let bytes = t.as_bytes();
    bytes.len() <= 4
        && bytes[0].is_ascii_digit()
        && bytes[1..].iter().all(|b| *b == b'+' || *b == b'-')
}

fn parse_number(text: &str) -> Option<f64> {
    let cleaned = text.trim();
    if cleaned.is_empty() {
        return None;
    }
    if let Ok(v) = cleaned.parse::<f64>() {
        return Some(v);
    }
    let mut buf = String::new();
    let mut started = false;
    for ch in cleaned.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            buf.push(ch);
            started = true;
        } else if ch == '-' && !started {
            buf.push(ch);
        } else if started {
            break;
        }
    }
    if buf.is_empty() || buf == "-" {
        None
    } else {
        buf.parse::<f64>().ok()
    }
}

fn find_unit(text: &str) -> Option<String> {
    let mut best: Option<(usize, &str)> = None;
    for unit in UNITS {
        if let Some(pos) = text.find(unit) {
            match best {
                Some((best_pos, best_unit)) => {
                    if pos < best_pos || (pos == best_pos && unit.len() > best_unit.len()) {
                        best = Some((pos, unit));
                    }
                }
                None => best = Some((pos, unit)),
            }
        }
    }
    best.map(|(_, u)| u.to_string())
}

/// 判断 token 是否为完整单位（避免把 `NRBC%`、`WBC-M` 中含有的 `%` 当作单位）。
fn is_unit_token(token: &str) -> bool {
    match find_unit(token) {
        Some(unit) => token.eq_ignore_ascii_case(&unit),
        None => false,
    }
}

fn arrow_hint(text: &str) -> Option<&'static str> {
    if text.contains('↑') || text.contains("▲") {
        Some("high")
    } else if text.contains('↓') || text.contains("▼") {
        Some("low")
    } else {
        None
    }
}

const HEADER_WORDS: &[&str] = &[
    "姓名", "性别", "年龄", "科室", "床号", "标本", "采样", "送检", "报告日期", "报告时间",
    "电话", "地址", "门诊号", "住院号", "条码", "申请", "医师", "审核", "打印", "页码",
    "仪器", "样本号", "诊断", "费别", "病人类型", "标本类型", "病区", "送检医生", "检验者",
    "报告者", "审核者", "本报告", "备注", "参考范围",
];

fn parse_single_line(line: &str, page_no: i64, dict_hit: bool) -> Option<ParsedItem> {
    let text = normalize(line);
    let text = text.trim();
    if text.chars().count() < 4 {
        return None;
    }
    if (text.contains("项目名称") || text.contains("检验项目"))
        && (text.contains("结果") || text.contains("参考"))
    {
        return None;
    }
    if text.contains("代号") && text.contains("参考范围") {
        return None;
    }
    // 页眉词可能在 PDF 中被拆成“仪 器”这类带空格形式，去空白后再判断。
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if HEADER_WORDS.iter().any(|w| compact.contains(w)) {
        return None;
    }
    if let Some(m) = date_re().find(text) {
        if m.as_str().len() >= 8 && !has_cjk(text) {
            return None;
        }
    }

    // 1) 参考范围
    let mut ref_min = None;
    let mut ref_max = None;
    let mut ref_text = None;
    let mut head_end = text.len();
    if let Some(caps) = range_re().captures(text) {
        let m = caps.get(0).unwrap();
        ref_min = caps.get(1).and_then(|c| c.as_str().parse::<f64>().ok());
        ref_max = caps.get(2).and_then(|c| c.as_str().parse::<f64>().ok());
        if let (Some(min), Some(max)) = (ref_min, ref_max) {
            if min > max {
                std::mem::swap(&mut ref_min, &mut ref_max);
            }
        }
        ref_text = Some(m.as_str().trim().to_string());
        head_end = head_end.min(m.start());
    } else if let Some(m) = mean_sd_re().find(text) {
        ref_text = Some(m.as_str().trim().to_string());
        head_end = head_end.min(m.start());
    } else if let Some(m) = upper_bound_re().find(text) {
        ref_max = upper_bound_re()
            .captures(m.as_str())
            .and_then(|c| c.get(1))
            .and_then(|c| c.as_str().parse::<f64>().ok());
        ref_text = Some(m.as_str().trim().to_string());
        head_end = head_end.min(m.start());
    } else if let Some(m) = lower_bound_re().find(text) {
        ref_min = lower_bound_re()
            .captures(m.as_str())
            .and_then(|c| c.get(1))
            .and_then(|c| c.as_str().parse::<f64>().ok());
        ref_text = Some(m.as_str().trim().to_string());
        head_end = head_end.min(m.start());
    }

    let head = &text[..head_end];
    let after = &text[head_end..];
    let unit = find_unit(after).or_else(|| find_unit(head));
    let arrow = arrow_hint(text);

    // 2) 代号 / 名称 / 结果 分词
    let tokens: Vec<&str> = head.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    let mut idx = 0;
    // 行首序号列（如「1 CD14-CD11b+ 中性粒细胞 ...」）：纯数字且后面还有代号/中文时跳过。
    if tokens.len() >= 4
        && tokens[0].chars().all(|c| c.is_ascii_digit())
        && (is_code_token(tokens[1]) || has_cjk(tokens[1]))
    {
        idx = 1;
    }
    let mut code: Option<String> = None;
    // 代号在前：WBC 白细胞 ... / %NEUT 中性粒细胞百分比 ... / CD14+ 单核细胞 ...
    if tokens.len() >= idx + 2
        && is_code_token(tokens[idx])
        && !is_numeric_result_token(tokens[idx])
        && !is_qualitative(tokens[idx])
        && arrow_hint(tokens[idx]).is_none()
        && tokens[idx + 1..].iter().any(|t| has_cjk(t))
    {
        code = Some(tokens[idx].to_string());
        idx += 1;
    }

    // 名称：连续的中文片段（定性中文结果如“黄色/清亮”需排除在名称之外）。
    // 归一化会把 `T细胞` / `NK细胞` 拆成 `T 细胞` / `NK 细胞`，
    // 因此紧跟中文的纯字母 token 要并入名称，不能被后面的“尾随代号”规则吃掉。
    let mut name_parts: Vec<&str> = Vec::new();
    while idx < tokens.len() {
        let token = tokens[idx];
        if has_cjk(token) && !is_qualitative(token) {
            name_parts.push(token);
            idx += 1;
            continue;
        }
        if !token.is_empty()
            && token.chars().all(|c| c.is_ascii_alphabetic())
            && !is_qualitative(token)
            && idx + 1 < tokens.len()
            && has_cjk(tokens[idx + 1])
        {
            name_parts.push(token);
            idx += 1;
            continue;
        }
        break;
    }
    // 中文名后紧跟代号：红细胞分布宽度 SD 46。
    // 这里必须无条件跳过该 token：若已有前置代号（RDW-SD），仍要把结果 token 对齐到第 3 位，
    // 否则会把“SD/CV”误当作结果导致整行丢弃。
    if idx < tokens.len()
        && is_code_token(tokens[idx])
        && !is_numeric_result_token(tokens[idx])
        && !is_qualitative(tokens[idx])
        && arrow_hint(tokens[idx]).is_none()
        && idx + 1 < tokens.len()
    {
        if code.is_none() {
            code = Some(tokens[idx].to_string());
        }
        idx += 1;
    }

    let mut name = name_parts.join("");
    // 名称中带括号代号：谷丙转氨酶(ALT)
    if let Some(open) = name.find('(') {
        if let Some(close) = name[open..].find(')') {
            let inner = name[open + 1..open + close].trim();
            if is_code_token(inner) && code.is_none() {
                code = Some(inner.to_string());
            }
            name = format!("{}{}", &name[..open], &name[open + close + 1..]);
        }
    }
    name = name
        .trim_matches(|c: char| c.is_whitespace() || c == ':' || c == '：' || c == '.' || c == '、')
        .to_string();
    let stripped = name
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '、')
        .to_string();
    if !stripped.is_empty() {
        name = stripped;
    }

    if name.chars().count() < 2 {
        if !dict_hit || code.is_none() {
            return None;
        }
        name = code.clone().unwrap_or_default();
    }

    // 少数版式把异常箭头放在结果前（PTH 甲状旁腺素 ↑ 122.6 ...），
    // 箭头仅作为判定提示，不能占据结果 token。
    while idx < tokens.len() && arrow_hint(tokens[idx]).is_some() {
        idx += 1;
    }

    // 3) 结果
    let result_token = tokens.get(idx)?;
    let result_text = result_token.trim().to_string();
    if result_text.is_empty() {
        return None;
    }
    let value = parse_number(&result_text);
    let qual = is_qualitative(&result_text);
    let cjk_result = has_cjk(&result_text) && !name_parts.is_empty();
    if value.is_none() && !qual && !cjk_result {
        return None;
    }

    // 4) 残余 token：补充单位 / 定性参考文本
    let mut ref_text = ref_text;
    let mut unit = unit;
    for tok in tokens.iter().skip(idx + 1) {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        if unit.is_none() {
            if let Some(u) = find_unit(t) {
                unit = Some(u);
                continue;
            }
        }
        if ref_text.is_none() && !is_code_token(t) && !is_qualitative(t) {
            if t.starts_with('/') || t.contains('-') || t.contains('±') {
                ref_text = Some(t.to_string());
            }
        }
    }

    // 5) 异常状态
    let computed_status = crate::utils::classify_abnormal(value, ref_min, ref_max, &result_text);
    let status = if computed_status == "unknown" {
        arrow
            .map(|hint| hint.to_string())
            .unwrap_or(computed_status)
    } else {
        computed_status
    };

    // 6) 置信度
    let mut confidence: f64 = 0.5;
    if ref_text.is_some() {
        confidence += 0.25;
    }
    if unit.is_some() {
        confidence += 0.12;
    }
    if dict_hit {
        confidence += 0.1;
    }
    if code.is_some() {
        confidence += 0.03;
    }
    let confidence = confidence.min(0.99);

    Some(ParsedItem {
        name,
        code,
        result_text,
        unit,
        ref_min,
        ref_max,
        ref_text,
        abnormal_status: status,
        confidence,
        page_no,
        raw: text.to_string(),
    })
}

/// 左右双栏报告被 OCR 合并为同一行时，提取第二（或后续）条记录。
fn extra_record(raw: &str, result_text: &str) -> Option<String> {
    // 有参考范围时：从第一段范围之后开始，避免把参考范围文本当成下一条记录。
    let tail = if let Some(m) = range_re().find(raw) {
        raw[m.end()..].trim().to_string()
    } else if let Some(pos) = raw.find(result_text) {
        raw[pos + result_text.len()..].trim().to_string()
    } else {
        return None;
    };

    let mut tokens: Vec<&str> = tail.split_whitespace().collect();
    // 跳过第一条记录的单位（如 10^9/L、%、/ul）与箭头；仅跳过完整单位 token。
    while !tokens.is_empty() {
        let first = tokens[0];
        if first.starts_with('↑') || first.starts_with('↓') {
            tokens.remove(0);
            continue;
        }
        if is_unit_token(first) {
            tokens.remove(0);
            continue;
        }
        break;
    }

    // 下一条记录的典型起点：代号 + 中文项目名 + 结果。
    if tokens.len() >= 3 && is_code_token(tokens[0]) && has_cjk(tokens[1]) {
        return Some(tokens.join(" "));
    }
    None
}

/// 解析一行；返回 1 条或 2 条记录（双栏 OCR 合并行）。
fn parse_line(line: &str, page_no: i64, dict_hit: bool) -> Vec<ParsedItem> {
    let Some(first) = parse_single_line(line, page_no, dict_hit) else {
        return Vec::new();
    };
    let mut out = vec![first.clone()];

    if let Some(remainder) = extra_record(&first.raw, &first.result_text) {
        if remainder.chars().count() < first.raw.chars().count() {
            for item in parse_line(&remainder, page_no, dict_hit) {
                let key = (
                    item.code.clone(),
                    item.name.clone(),
                    item.result_text.clone(),
                    item.page_no,
                );
                let exists = out.iter().any(|i| {
                    i.code == key.0
                        && i.name == key.1
                        && i.result_text == key.2
                        && i.page_no == key.3
                });
                if !exists {
                    out.push(item);
                }
            }
        }
    }

    out
}

/// 从一行文本中截取医院名称。
///
/// 按列输出后页眉常见“尿常规 河南省人民医院检验报告单 样本号：43”这类拼接行，
/// 直接整行当医院会带进杂质，这里只取“XX医院/卫生院/保健院…”这一段。
fn extract_hospital(line: &str) -> Option<String> {
    const SUFFIXES: [&str; 8] = [
        "医院",
        "卫生院",
        "保健院",
        "体检中心",
        "门诊部",
        "医学检验中心",
        "临床检验中心",
        "医学检验",
    ];
    for suffix in SUFFIXES {
        let Some(pos) = line.rfind(suffix) else {
            continue;
        };
        let end = pos + suffix.len();
        let mut start = end;
        for (idx, ch) in line[..end].char_indices().rev() {
            if ch.is_whitespace()
                || ch.is_ascii_digit()
                || "，,。:：;；/|、（）()【】[]-—–·.".contains(ch)
            {
                break;
            }
            start = idx;
        }
        let name = line[start..end].trim();
        let count = name.chars().count();
        let has_cjk = name.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
        if (2..=30).contains(&count) && has_cjk {
            return Some(name.to_string());
        }
    }
    None
}

pub fn parse_report(text: &str, page_no: i64, dict_names: &[String]) -> ParsedReport {
    let mut report = ParsedReport::default();
    let cleaned = fix_ocr_artifacts(text);
    let lines: Vec<&str> = cleaned.lines().collect();

    for line in lines.iter().take(30) {
        let l = normalize(line);
        let l = l.trim();
        if l.is_empty() {
            continue;
        }
        if report.hospital.is_none() {
            if let Some(name) = extract_hospital(l) {
                report.hospital = Some(name);
            }
        }
        // 优先使用“标本采样时间”，它最接近实际检查时间。
        if report.exam_date.is_none() && (l.contains("采样") || l.contains("标本采集")) {
            report.exam_date = parse_exam_datetime(l);
        }
    }

    // 未找到采样时间时，退回页眉中出现的第一个日期/时间。
    if report.exam_date.is_none() {
        for line in lines.iter().take(30) {
            if let Some(value) = parse_exam_datetime(&normalize(line)) {
                report.exam_date = Some(value);
                break;
            }
        }
    }

    let lower_text = text.to_lowercase();
    let type_rules: &[(&str, &str)] = &[
        ("血常规", "血常规"),
        ("尿常规", "尿常规"),
        ("肝功能", "肝功能"),
        ("肾功能", "肾功能"),
        ("血脂", "血脂"),
        ("血糖", "血糖"),
        ("电解质", "电解质"),
        ("ct", "影像检查"),
        ("超声", "影像检查"),
        ("b超", "影像检查"),
        ("x线", "影像检查"),
        ("生化", "生化检查"),
    ];
    report.report_type = type_rules
        .iter()
        .find(|(k, _)| lower_text.contains(k))
        .map(|(_, v)| v.to_string());

    let mut seen: Vec<(Option<String>, String, String, i64)> = Vec::new();
    for line in lines {
        let probe = normalize(line);
        let probe_trim = probe.trim();
        let dict_hit = dict_names
            .iter()
            .any(|n| !n.is_empty() && probe_trim.contains(n.as_str()));
        for item in parse_line(line, page_no, dict_hit) {
            let key = (
                item.code.clone(),
                item.name.clone(),
                item.result_text.clone(),
                item.page_no,
            );
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            report.items.push(item);
        }
    }

    report
}

pub fn report_name_from_filename(filename: &str) -> String {
    let stem = filename
        .rsplit_once('.')
        .map(|(a, _)| a)
        .unwrap_or(filename)
        .trim();
    if stem.is_empty() {
        "未命名报告".to_string()
    } else {
        stem.chars().take(60).collect()
    }
}

#[cfg(test)]
mod hospital_tests {
    use super::{extract_hospital, fix_ocr_artifacts, is_code_token, parse_report};

    #[test]
    fn hospital_is_cut_out_of_merged_header_line() {
        let text = "尿常规 河南省人民医院检验报告单 样本号：43\nCOL 颜色 浅黄色";
        let report = parse_report(text, 1, &[]);
        assert_eq!(report.hospital.as_deref(), Some("河南省人民医院"));
    }

    #[test]
    fn code_token_accepts_greek_suffixes_and_joins_split_form() {
        assert!(is_code_token("IFN-α"));
        assert!(is_code_token("IL-1β"));
        assert!(is_code_token("IFN-γ"));
        assert!(is_code_token("TNF-α"));
        assert!(!is_code_token("IFN- α"), "空格未合并前不是合法代号");
        assert_eq!(
            fix_ocr_artifacts("IFN- α\nIL-1 β\nIFN -γ\nTNF- α"),
            "IFN-α\nIL-1β\nIFN-γ\nTNF-α"
        );
    }

    /// 12 项细胞因子：含希腊字母的代号不能被解析丢弃。
    #[test]
    fn parses_all_twelve_cytokine_codes() {
        let text = [
            "IL-5 白细胞介素-5 4.12 ≤3.1 pg/mL",
            "IFN-α 干扰素α 2.31 ≤8.5 pg/mL",
            "IL-2 白细胞介素-2 3.44 ≤7.5 pg/mL",
            "IL-6 白细胞介素-6 1.26 ≤5.4 pg/mL",
            "IL-1β 白细胞介素-1β 5.18 ≤12.4 pg/mL",
            "IL-10 白细胞介素-10 6.22 ≤12.9 pg/mL",
            "IFN-γ 干扰素γ 8.35 ≤23.1 pg/mL",
            "IL-8 白细胞介素-8 7.41 ≤20.6 pg/mL",
            "IL-17A 白细胞介素-17A 9.12 ≤21.4 pg/mL",
            "IL-4 白细胞介素-4 2.84 ≤8.9 pg/mL",
            "IL-12P70 白细胞介素-12P70 3.16 ≤14.7 pg/mL",
            "TNF-α 肿瘤坏死因子α 4.73 ≤19.8 pg/mL",
        ]
        .join("\n");
        let report = parse_report(&text, 1, &[]);
        let codes: Vec<&str> = report
            .items
            .iter()
            .map(|i| i.code.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(report.items.len(), 12, "12 行细胞因子都应解析出来");
        assert_eq!(
            codes,
            vec![
                "IL-5", "IFN-α", "IL-2", "IL-6", "IL-1β", "IL-10", "IFN-γ", "IL-8",
                "IL-17A", "IL-4", "IL-12P70", "TNF-α"
            ]
        );
    }

    #[test]
    fn hospital_keeps_full_name_without_noise() {
        assert_eq!(
            extract_hospital("郑州大学第一附属医院"),
            Some("郑州大学第一附属医院".to_string())
        );
        assert_eq!(extract_hospital("检验科"), None);
        assert_eq!(extract_hospital("样本号：43"), None);
    }

    /// 流式细胞报告：行首「序号」+ 含 + 的 CD 代号，8 项都不能丢。
    #[test]
    fn parse_flow_cytometry_rows_with_serial_and_cd_codes() {
        let text = include_str!("../../../tests/fixtures/flow_cytometry_pdfplumber.txt");
        let report = parse_report(text, 1, &[]);
        assert_eq!(report.items.len(), 8, "8 行项目都应解析出来");
        assert_eq!(report.items[0].code.as_deref(), Some("CD14-CD11b+"));
        assert_eq!(report.items[0].name, "中性粒细胞");
        assert_eq!(report.items[0].result_text, "69.10");
        assert_eq!(report.items[6].code.as_deref(), Some("NLR"));
        assert_eq!(report.items[6].abnormal_status, "high");
    }
}
