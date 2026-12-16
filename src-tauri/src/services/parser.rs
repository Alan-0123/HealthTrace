//! 检测报告文本解析：把 PDF 文本层 / OCR 文本转换为结构化候选项目。
//!
//! 支持两类常见版式（已用真实血常规、尿常规、流式、细胞因子、生化组合报告验证）：
//! 1. 中文名在前 + 可选英文缩写：`谷丙转氨酶(ALT) 56 U/L 9-50`
//! 2. 代号在前 + 中文名 + 结果 + 参考范围（单位并入参考范围）：
//!    `WBC 白细胞 7.70 3.5—9.5 10^9/L`、`%NEUT 中性粒细胞百分比 75.3 40—75 % ↑`
//! 定性结果（- / ± / + / 黄色 / 清亮）与异常箭头（↑/↓）均能识别。
//!
//! 扩展性约定（新增报告单时优先改常量/字典，不改解析流程）：
//! - 页脚/免责话术等噪声行 → `NOISE_MARKERS` 追加；
//! - 新单位 → `UNIT_ALIASES` 追加（按完整 token 匹配，规范写法在前）；
//! - 新报告类型关键词 → `REPORT_TYPE_RULES` 追加（命中多个类型时不推断）；
//! - 项目名称里的括号注释（`(9-HR)`、`（免费）`、`(ALT)`）→ 由通用清理规则处理；
//! - 字典项目 → 检查字典维护 / 字典导入 / 数据库迁移播种。
//!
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

/// 页脚/说明性噪声标记：行内出现任一即整行忽略。
/// 新增报告单若出现新的固定免责话术/脚注，只需在此追加，无需改解析逻辑。
const NOISE_MARKERS: &[&str] = &[
    "互认项目",
    "标识等同",
    "省份之间",
    "仅反映此检验标本",
    "仅对本次标本",
    "仅对检测的标本",
    "本报告仅对",
    "供临床医生参考",
    "仅对来样负责",
    "本次检测结果仅",
];

/// 报告类型关键词表：命中多个不同细分类型（多组合报告）时不推断类型。
/// 新增报告类型只需在此追加（关键词, 类型）。
const REPORT_TYPE_RULES: &[(&str, &str)] = &[
    ("血常规", "血常规"),
    ("尿常规", "尿常规"),
    ("肝功能", "肝功能"),
    ("肾功能", "肾功能"),
    ("血脂", "血脂"),
    ("血糖", "血糖"),
    ("电解质", "电解质"),
    ("心电图", "心电图"),
    ("ct", "影像检查"),
    ("超声", "影像检查"),
    ("b超", "影像检查"),
    ("x线", "影像检查"),
    ("生化", "生化检查"),
];

/// 分层目标值参考（如“健康人群 宜<3.4”“中高危人群 宜<2.6”）的人群标签。
const TIER_GROUP_PATTERN: &str =
    "健康人群|中高危人群|极高危人群|超高危人群|高危人群|中危人群|低危人群|一般人群";

/// 常见检验单位及别名：按“完整 token”比对（可剥掉紧贴在前面的数值/范围），
/// 避免短单位 `s` 命中 `mOsm/L`、`cysc` 这类单词内部。
/// 新增单位只需在此追加（规范写法, 可接受别名）。
const UNIT_ALIASES: &[(&str, &[&str])] = &[
    ("10^9/L", &["10^9/L", "×10^9/L"]),
    ("10^12/L", &["10^12/L", "×10^12/L"]),
    ("mmol/L", &["mmol/L"]),
    ("μmol/L", &["μmol/L", "umol/L", "µmol/L"]),
    ("mg/dL", &["mg/dL"]),
    ("mg/L", &["mg/L"]),
    ("g/L", &["g/L"]),
    ("g/dL", &["g/dL"]),
    ("U/L", &["U/L"]),
    ("IU/L", &["IU/L"]),
    ("IU/mL", &["IU/mL"]),
    ("ng/mL", &["ng/mL"]),
    ("pg/mL", &["pg/mL"]),
    ("mIU/L", &["mIU/L"]),
    ("μIU/mL", &["μIU/mL", "uIU/mL"]),
    ("mmHg", &["mmHg"]),
    ("kg/m2", &["kg/m2", "kg/m²"]),
    ("mS/cm", &["mS/cm"]),
    ("mOsm/L", &["mOsm/L"]),
    ("ml/min", &["ml/min", "mL/min"]),
    ("/HPF", &["/HPF"]),
    ("/ul", &["/ul", "/uL"]),
    ("fL", &["fL"]),
    ("pg", &["pg"]),
    ("s", &["s"]),
    ("%", &["%"]),
    ("秒", &["秒"]),
];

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

fn tier_reference_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"({TIER_GROUP_PATTERN})\s*宜?\s*([<≤＜])\s*(\d+(?:\.\d+)?)"
        ))
        .expect("tier reference regex")
    })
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

/// 常见单位的规范写法（按完整 token 识别；单位紧贴数值/范围时先剥掉前缀再识别）。
fn unit_of_token(token: &str) -> Option<&'static str> {
    let t = token.trim();
    if t.is_empty() {
        return None;
    }
    let exact = UNIT_ALIASES.iter().find_map(|(canonical, aliases)| {
        aliases
            .iter()
            .find(|alias| t == **alias || t.eq_ignore_ascii_case(alias))
            .map(|_| *canonical)
    });
    if exact.is_some() {
        return exact;
    }
    // 单位紧贴参考范围或结果：12--88pg/mL、75.3%
    let stripped = t.trim_start_matches(|c: char| {
        c.is_ascii_digit()
            || matches!(c, '.' | '-' | '~' | '—' | '–' | '+' | '≤' | '≥' | '<' | '>')
    });
    if stripped.len() < t.len() && !stripped.is_empty() {
        return UNIT_ALIASES.iter().find_map(|(canonical, aliases)| {
            aliases
                .iter()
                .find(|alias| stripped == **alias || stripped.eq_ignore_ascii_case(alias))
                .map(|_| *canonical)
        });
    }
    None
}

fn find_unit(text: &str) -> Option<String> {
    let mut best: Option<(usize, &'static str)> = None;
    let mut cursor = 0usize;
    for raw_token in text.split_whitespace() {
        let pos = text[cursor..]
            .find(raw_token)
            .map(|p| cursor + p)
            .unwrap_or(cursor);
        cursor = pos + raw_token.len();
        if let Some(unit) = unit_of_token(raw_token) {
            match best {
                Some((best_pos, _)) if best_pos <= pos => {}
                _ => best = Some((pos, unit)),
            }
        }
    }
    best.map(|(_, unit)| unit.to_string())
}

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

/// PDF 文本层偶发“每个字符印两遍”（如 `标标本本采样时间:: 22002266//1122//1122`）。
/// 仅在整行非空白字符呈严格成对重复时折叠，避免误伤正常数据。
fn is_doubled_line(line: &str) -> bool {
    let chars: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.len() < 6 || chars.len() % 2 != 0 {
        return false;
    }
    if !chars.iter().any(|c| ('\u{4e00}'..='\u{9fff}').contains(c)) {
        return false;
    }
    chars.chunks_exact(2).all(|pair| pair[0] == pair[1])
}

fn unfold_doubled_line(line: &str) -> String {
    if !is_doubled_line(line) {
        return line.to_string();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() / 2 + 1);
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            if !out.ends_with(' ') {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if i + 1 < chars.len() && chars[i + 1] == chars[i] {
            out.push(chars[i]);
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out.trim().to_string()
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

/// 代号/缩写合法字符：字母数字、希腊字母以及 `# % - . ' _ + ( ) /`
/// （覆盖 #NEUT、%NEUT、NRBC#、X'TAL、Cond.、RDW-SD、CD14-CD11b+、IFN-α、IL-1β、A/G 等）。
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
            || matches!(c, '#' | '%' | '-' | '.' | '\'' | '_' | '(' | ')' | '+' | '/')
    })
}

/// 形如 `Ca(校正)`：字母代号 + 中文限定括号，整体作为项目代号。
fn is_code_token_with_cjk_qualifier(token: &str) -> bool {
    let t = token.trim();
    if let Some(open) = t.find('(') {
        if t.ends_with(')') {
            let base = t[..open].trim();
            let inner = t[open + 1..t.len() - 1].trim();
            return !base.is_empty()
                && is_code_token(base)
                && !inner.is_empty()
                && inner.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
        }
    }
    false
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

fn arrow_hint(text: &str) -> Option<&'static str> {
    if text.contains('↑') || text.contains("▲") {
        Some("high")
    } else if text.contains('↓') || text.contains("▼") {
        Some("low")
    } else {
        None
    }
}

/// 异常箭头集合：只用于“纯箭头 token”的识别与结果 token 剥离。
fn is_arrow_char(ch: char) -> bool {
    matches!(ch, '↑' | '↓' | '▲' | '▼')
}

fn is_standalone_arrow(token: &str) -> bool {
    let t = token.trim();
    !t.is_empty() && t.chars().all(is_arrow_char)
}

/// 结果 token 去掉紧贴的箭头（`3.90↓` → `3.90`），箭头语义由整行 arrow_hint 负责。
fn strip_result_arrow(token: &str) -> &str {
    token.trim().trim_end_matches(is_arrow_char)
}

fn is_result_token(token: &str) -> bool {
    let t = token.trim();
    if t.is_empty() || is_standalone_arrow(t) {
        return false;
    }
    let core = strip_result_arrow(t);
    is_numeric_result_token(core) || is_qualitative(t)
}

/// 去掉名称 token 的前导标记（互认项目 `*` 等）。
fn strip_leading_marks(text: &str) -> &str {
    text.trim_start_matches(|c: char| matches!(c, '*' | '☆' | '★'))
}

/// 名称中括号注释的统一清理：
/// - 括号内是“有效代号”（以字母/希腊字母开头，如 `(ALT)`、`(UF)`）→ 尚无代号时回填为 code；
/// - 括号内是标记/说明（`(9-HR)`、`（免费）`、`(高倍视野)`）→ 直接丢弃；
/// - 全部括号段都会被剥掉，不再只剥第一对。
fn clean_name_token(token: &str, code: &mut Option<String>) -> String {
    let mut out = String::new();
    let chars: Vec<char> = token.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '(' || ch == '（' {
            if let Some(rel) = chars[i + 1..].iter().position(|c| *c == ')' || *c == '）') {
                let inner: String = chars[i + 1..i + 1 + rel].iter().collect();
                let inner = inner.trim();
                let looks_like_code = is_code_token(inner)
                    && inner
                        .chars()
                        .next()
                        .map(|c| c.is_ascii_alphabetic() || is_greek_letter(c))
                        .unwrap_or(false);
                if looks_like_code && code.is_none() {
                    *code = Some(inner.to_string());
                }
                i += rel + 2;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn finalize_name(raw: &str) -> String {
    let mut name = strip_leading_marks(raw.trim()).to_string();
    // 名称内部不应有空白（OCR 逐字分词、PDF 中英文边界补空格都会产生）
    name = name.chars().filter(|c| !c.is_whitespace()).collect();
    // 去掉前导“序号.” / “序号、”
    let trimmed = name.trim_start_matches(|c: char| c.is_ascii_digit());
    if trimmed.len() < name.len() {
        let rest = trimmed.trim_start_matches(|c: char| matches!(c, '.' | '、' | '）' | ')'));
        if rest.len() < trimmed.len() && !rest.is_empty() {
            name = rest.to_string();
        }
    }
    name.trim_matches(|c: char| matches!(c, ':' | '：' | '.' | '、' | ',' | ';' | '；'))
        .to_string()
}

/// 从参考文本尾部收集分层目标值（如 `健康人群<3.4；中高危人群<2.6`）。
fn collect_tier_text(tail: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for caps in tier_reference_re().captures_iter(tail) {
        let group = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let symbol = caps.get(2).map(|m| m.as_str()).unwrap_or("<");
        let value = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        if group.is_empty() || value.is_empty() {
            continue;
        }
        let op = if symbol == "≤" { "≤" } else { "<" };
        parts.push(format!("{group}{op}{value}"));
    }
    parts.join("；")
}

/// 分层目标值的续行（整行以人群标签开头，如 `中高危人群 宜<2.6`）。
fn tier_continuation(line: &str) -> Option<String> {
    let m = tier_reference_re().find(line)?;
    if m.start() != 0 {
        return None;
    }
    let text = collect_tier_text(line);
    if text.is_empty() {
        None
    } else {
        Some(text)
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
    // 页脚免责/互认说明等噪声行
    if NOISE_MARKERS.iter().any(|w| compact.contains(w)) {
        return None;
    }
    if let Some(m) = date_re().find(text) {
        if m.as_str().len() >= 8 && !has_cjk(text) {
            return None;
        }
    }

    // 1) 参考范围 / 分层目标值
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
    } else if let Some(m) = tier_reference_re().find(text) {
        // 分层目标值（健康人群/中高危… 宜<数值）：保留完整分层文本，不当作数值上下限参与判定。
        let tier = collect_tier_text(&text[m.start()..]);
        if !tier.is_empty() {
            ref_text = Some(tier);
            head_end = head_end.min(m.start());
        } else if let Some(m) = upper_bound_re().find(text) {
            ref_max = upper_bound_re()
                .captures(m.as_str())
                .and_then(|c| c.get(1))
                .and_then(|c| c.as_str().parse::<f64>().ok());
            ref_text = Some(m.as_str().trim().to_string());
            head_end = head_end.min(m.start());
        }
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

    // 2) 代号 / 名称 / 结果
    let tokens: Vec<&str> = head.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    let mut idx = 0usize;
    // 行首序号列（如「1 CD14-CD11b+ 中性粒细胞 ...」）：纯数字且后面还有代号/中文时跳过。
    if tokens.len() >= 4
        && tokens[0].chars().all(|c| c.is_ascii_digit())
        && (is_code_token(tokens[1])
            || is_code_token_with_cjk_qualifier(tokens[1])
            || has_cjk(tokens[1]))
    {
        idx = 1;
    }

    let mut code: Option<String> = None;

    // PDF 归一化会在汉字与字母之间补空格（“非HDL-C” → “非 HDL-C”）；
    // 行首“单字中文 + 代号 token”且在更后面还有中文名称时，合并回一个整体代号。
    let mut leading_merged: Option<String> = None;
    if tokens.len() >= idx + 3
        && tokens[idx].chars().count() == 1
        && has_cjk(tokens[idx])
        && !is_result_token(tokens[idx + 1])
        && (is_code_token(tokens[idx + 1]) || is_code_token_with_cjk_qualifier(tokens[idx + 1]))
        && tokens[idx + 2..].iter().any(|t| has_cjk(t))
    {
        leading_merged = Some(format!("{}{}", tokens[idx], tokens[idx + 1]));
    }

    let first_is_code = leading_merged.is_some()
        || is_code_token(tokens[idx])
        || is_code_token_with_cjk_qualifier(tokens[idx]);
    if first_is_code
        && tokens.len() >= idx + 2
        && !is_result_token(tokens[idx])
        && tokens[idx + 1..].iter().any(|t| has_cjk(t))
    {
        if let Some(merged) = &leading_merged {
            code = Some(merged.clone());
            idx += 2;
        } else {
            code = Some(tokens[idx].to_string());
            idx += 1;
        }
    }

    // 名称：结果 token 之前的所有 token 归入名称（括号注释清理，单字母尾缀并回名称）。
    let mut name_buf = String::new();
    let mut result_idx: Option<usize> = None;
    while idx < tokens.len() {
        let tok = tokens[idx];
        if is_standalone_arrow(tok) {
            idx += 1;
            continue;
        }
        if is_result_token(tok) {
            result_idx = Some(idx);
            break;
        }
        let cleaned = clean_name_token(tok, &mut code);
        let cleaned = strip_leading_marks(cleaned.trim()).to_string();
        if cleaned.is_empty() {
            idx += 1;
            continue;
        }
        let ascii_code_like = !has_cjk(&cleaned)
            && is_code_token(&cleaned)
            && !is_qualitative(&cleaned);
        if ascii_code_like {
            let single_latin = cleaned.chars().count() == 1
                && cleaned
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_alphabetic())
                    .unwrap_or(false);
            if single_latin {
                let next_is_name = tokens
                    .get(idx + 1)
                    .map(|t| has_cjk(t))
                    .unwrap_or(false);
                // 名称尾缀（胱抑素C）/名称前缀（T细胞）并回名称；名称后的单字母代号（钾 K 4.30）作为代号。
                if !(!next_is_name && code.is_none() && !name_buf.is_empty()) {
                    name_buf.push_str(&cleaned);
                    idx += 1;
                    continue;
                }
                code = Some(cleaned);
                idx += 1;
                continue;
            }
            // 名称后紧跟的多字母代号/尾缀（白细胞计数 WBC / 红细胞分布宽度 SD）：
            // 尚无代号时作为 code，已有代号时忽略。
            if code.is_none() {
                code = Some(cleaned);
            }
            idx += 1;
            continue;
        }
        name_buf.push_str(&cleaned);
        idx += 1;
    }

    let result_idx = result_idx?;
    let result_text = strip_result_arrow(tokens[result_idx]).trim().to_string();
    if result_text.is_empty() {
        return None;
    }
    let value = parse_number(&result_text);
    let qual = is_qualitative(&result_text);
    if value.is_none() && !qual {
        return None;
    }

    let mut name = finalize_name(&name_buf);
    if name.is_empty() {
        match &code {
            Some(c) => name = c.clone(),
            None => return None,
        }
    }
    if name.chars().count() < 2 && !has_cjk(&name) {
        return None;
    }

    // 4) 残余 token：补充单位 / 定性参考文本
    let mut ref_text = ref_text;
    let mut unit = unit;
    for tok in tokens.iter().skip(result_idx + 1) {
        let t = tok.trim();
        if t.is_empty() || is_standalone_arrow(t) {
            continue;
        }
        if unit.is_none() {
            if let Some(u) = unit_of_token(t) {
                unit = Some(u.to_string());
                continue;
            }
        }
        if ref_text.is_none() && !is_code_token(t) && !is_qualitative(t) {
            if t.starts_with('/') || t.contains('-') || t.contains('±') {
                ref_text = Some(t.to_string());
            }
        }
    }

    // 5) 异常状态：范围判定优先，算不出时用整行箭头兜底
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
        if unit_of_token(first).is_some() {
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

fn report_type_from_text(lower_text: &str) -> Option<String> {
    let mut hits: Vec<&str> = Vec::new();
    for (keyword, kind) in REPORT_TYPE_RULES {
        let matched = if keyword.is_ascii() && keyword.len() <= 4 {
            lower_text
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|token| token == *keyword)
        } else {
            lower_text.contains(keyword)
        };
        if matched && !hits.contains(kind) {
            hits.push(kind);
        }
    }
    // 多组合报告（血脂 + 电解质 + 生化…）无法归结为单一类型，宁可不填，避免误导报告名与分类提示。
    if hits.len() == 1 {
        Some(hits[0].to_string())
    } else {
        None
    }
}

pub fn parse_report(text: &str, page_no: i64, dict_names: &[String]) -> ParsedReport {
    let mut report = ParsedReport::default();
    let cleaned = fix_ocr_artifacts(text);
    // 先折叠页脚重影（每个字印两遍），再逐行解析；备注/日期/脚注都受益。
    let lines: Vec<String> = cleaned.lines().map(unfold_doubled_line).collect();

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
    report.report_type = report_type_from_text(&lower_text);

    let mut seen: Vec<(Option<String>, String, String, i64)> = Vec::new();
    for line in &lines {
        let probe = normalize(line);
        let probe_trim = probe.trim();
        if probe_trim.is_empty() {
            continue;
        }

        // 分层目标值续行（如“中高危人群 宜<2.6”）：并入上一条项目的参考文本，不单独成项。
        if let Some(extra) = tier_continuation(probe_trim) {
            if let Some(prev) = report.items.last_mut() {
                let is_tiered = prev
                    .ref_text
                    .as_deref()
                    .map(|t| t.contains("人群<") || t.contains("人群≤"))
                    .unwrap_or(false);
                if is_tiered {
                    if !prev.ref_text.as_deref().unwrap_or("").contains(&extra) {
                        let merged = match prev.ref_text.as_deref() {
                            Some(existing) if !existing.is_empty() => {
                                format!("{existing}；{extra}")
                            }
                            _ => extra,
                        };
                        prev.ref_text = Some(merged);
                    }
                    if prev.unit.is_none() {
                        if let Some(unit) = find_unit(probe_trim) {
                            prev.unit = Some(unit);
                        }
                    }
                    continue;
                }
            }
        }

        // 独立成行的单位（分层说明被拆行后，单位单独落在下一行）：补到上一条项目。
        if probe_trim.split_whitespace().count() == 1 {
            if let Some(unit) = unit_of_token(probe_trim) {
                if let Some(prev) = report.items.last_mut() {
                    if prev.unit.is_none() {
                        prev.unit = Some(unit.to_string());
                        continue;
                    }
                }
            }
        }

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
    use super::{
        extract_hospital, fix_ocr_artifacts, is_code_token, is_doubled_line, parse_report,
        report_type_from_text, unfold_doubled_line,
    };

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
        assert!(is_code_token("A/G"));
        assert!(is_code_token("Ca(校正)") || super::is_code_token_with_cjk_qualifier("Ca(校正)"));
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

    #[test]
    fn doubled_footer_line_is_detected_and_unfolded() {
        let raw = "标标本本采采样样时时间间:: 22002266//1122//1122 0088::1188";
        assert!(is_doubled_line(raw));
        assert_eq!(unfold_doubled_line(raw), "标本采样时间: 2026/12/12 08:18");
        assert!(!is_doubled_line("WBC 白细胞 5.21 3.5--9.5 10^9/L"));
        assert!(!is_doubled_line("总胆红素 11.55 5--21 μmol/L"));

        // 重影页里的采样时间经折叠后仍可解析
        let page = "河南省人民医院检验报告单\n标标本本采采样样时时间间:: 22002266//1122//1122 0088::1188\n";
        let report = parse_report(page, 1, &[]);
        assert_eq!(report.exam_date.as_deref(), Some("2026-12-12 08:18:00"));
    }

    #[test]
    fn mixed_panel_report_leaves_report_type_empty() {
        assert_eq!(report_type_from_text("血脂四项 肾功+电解质 生化室电话"), None);
        assert_eq!(
            report_type_from_text("血常规 河南省人民医院检验报告单"),
            Some("血常规".to_string())
        );
    }

    #[test]
    fn parses_items_with_mutual_recognition_suffix_and_slash_code() {
        let text = [
            "ALT *丙氨酸氨基转移酶(9-HR) 15.1 9--50 U/L",
            "A/G 白球比 1.8 1.2--2.3",
            "AG 阴离子间隙(免费) 3.90↓ 8--16 mmol/L",
            "Ca(校正) 校正钙(免费) 2.31 mmol/L",
            "Cysc 胱抑素C 1.138 ↑ 0.55--1.05 mg/L",
        ]
        .join("\n");
        let report = parse_report(&text, 1, &[]);
        assert_eq!(report.items.len(), 5, "{:?}", report.items);

        let alt = &report.items[0];
        assert_eq!(alt.name, "丙氨酸氨基转移酶");
        assert_eq!(alt.code.as_deref(), Some("ALT"));
        assert_eq!(alt.result_text, "15.1");
        assert_eq!((alt.ref_min, alt.ref_max), (Some(9.0), Some(50.0)));

        let ratio = &report.items[1];
        assert_eq!(ratio.code.as_deref(), Some("A/G"));
        assert_eq!(ratio.name, "白球比");
        assert_eq!(ratio.result_text, "1.8");

        let ag = &report.items[2];
        assert_eq!(ag.code.as_deref(), Some("AG"));
        assert_eq!(ag.name, "阴离子间隙");
        assert_eq!(ag.result_text, "3.90");
        assert_eq!(ag.abnormal_status, "low");
        assert_eq!(ag.unit.as_deref(), Some("mmol/L"));

        let ca = &report.items[3];
        assert_eq!(ca.code.as_deref(), Some("Ca(校正)"));
        assert_eq!(ca.name, "校正钙");
        assert_eq!(ca.result_text, "2.31");
        assert_eq!(ca.abnormal_status, "unknown");

        let cysc = &report.items[4];
        assert_eq!(cysc.code.as_deref(), Some("Cysc"));
        assert_eq!(cysc.name, "胱抑素C");
        assert_eq!(cysc.unit.as_deref(), Some("mg/L"));
        assert_eq!(cysc.abnormal_status, "high");
    }

    #[test]
    fn non_hdl_row_is_not_swallowed_by_hdl_and_keeps_tiered_reference() {
        let text = [
            "LDL-C *低密度脂蛋白胆固醇(9-HR) 2.296 健康人群 宜<3.4",
            "中高危人群 宜<2.6",
            "极高危人群 宜 <1.8",
            "超高危人群 宜<1.4 中高危人群指患有糖",
            "尿病、高血压、高脂血症、CKD 等疾病，极高",
            "mmol/L",
            "非 HDL-C 非高密度脂蛋白胆固醇 (免费) 2.829 健康人群 宜<4.2",
            "中高危人群 宜<3.4",
            "极高危人群 宜<2.6",
            "超高危人群 宜<2.2 mmol/L",
        ]
        .join("\n");
        let report = parse_report(&text, 1, &[]);
        assert_eq!(report.items.len(), 2, "{:?}", report.items);

        let ldl = &report.items[0];
        assert_eq!(ldl.code.as_deref(), Some("LDL-C"));
        assert_eq!(ldl.name, "低密度脂蛋白胆固醇");
        assert_eq!(ldl.result_text, "2.296");
        assert_eq!(ldl.abnormal_status, "unknown", "分层目标值不直接参与异常判定");
        assert_eq!((ldl.ref_min, ldl.ref_max), (None, None), "分层目标值不得当普通上下限");
        assert_eq!(
            ldl.ref_text.as_deref(),
            Some("健康人群<3.4；中高危人群<2.6；极高危人群<1.8；超高危人群<1.4")
        );
        assert_eq!(ldl.unit.as_deref(), Some("mmol/L"));

        let non_hdl = &report.items[1];
        assert_eq!(non_hdl.code.as_deref(), Some("非HDL-C"));
        assert_eq!(non_hdl.name, "非高密度脂蛋白胆固醇");
        assert_eq!(non_hdl.result_text, "2.829");
        assert_eq!((non_hdl.ref_min, non_hdl.ref_max), (None, None));
        assert_eq!(
            non_hdl.ref_text.as_deref(),
            Some("健康人群<4.2；中高危人群<3.4；极高危人群<2.6；超高危人群<2.2")
        );
        assert_eq!(non_hdl.unit.as_deref(), Some("mmol/L"));
    }

    #[test]
    fn units_are_matched_by_token_not_substring() {
        let text = [
            "OSM 血晶体渗透压 305.25 280--320 mOsm/L",
            "RBP 视黄醇结合蛋白 36.70 25--70 mg/l",
            "eGFR 肾小球滤过率(免费) 75.93 ↓ 90--125(eGFR计算参考CKD-EPI 2021cysc-",
            "CR公式) ml/min",
        ]
        .join("\n");
        let report = parse_report(&text, 1, &[]);
        assert_eq!(report.items.len(), 3, "{:?}", report.items);
        assert_eq!(report.items[0].unit.as_deref(), Some("mOsm/L"));
        assert_eq!(report.items[1].unit.as_deref(), Some("mg/L"));
        assert_eq!(report.items[2].name, "肾小球滤过率");
        assert_eq!(report.items[2].code.as_deref(), Some("eGFR"));
        assert_eq!(report.items[2].unit, None, "不得把 cysc 里的 s 当单位");
        assert_eq!(report.items[2].abnormal_status, "low");
    }
}
