//! 组合生化报告（11111.pdf 脱敏样例）解析 / 字典匹配回归测试。
//!
//! 锁定以下能力，防止后续改解析器时回退：
//! - 互认项目后缀 `(9-HR)`、`*` 前缀、`（免费）` 后缀不污染名称、结果；
//! - 斜杠代号 `A/G`、带中文限定括号代号 `Ca(校正)`、贴结果箭头 `3.90↓`；
//! - 非HDL-C 不再被误认成 HDL-C；
//! - 分层目标值（健康人群/中高危… 宜<数值）保留为参考文本、不参与数值判定；
//! - 页脚重影折叠与噪声行过滤；
//! - v11 字典补齐后 32 项全部匹配，且 5 项异常判定正确。

use health_trace_lib::database::migrations;
use health_trace_lib::database::repository::candidate as cand_repo;
use health_trace_lib::database::repository::dictionary as dict_repo;
use health_trace_lib::models::CandidateItemInput;
use health_trace_lib::services::parser::{self, ParsedReport};
use health_trace_lib::services::pdf_service;
use rusqlite::Connection;

fn merge_parsed(target: &mut ParsedReport, src: ParsedReport) {
    if target.hospital.is_none() {
        target.hospital = src.hospital;
    }
    if target.report_type.is_none() {
        target.report_type = src.report_type;
    }
    if target.exam_date.is_none() {
        target.exam_date = src.exam_date;
    }
    target.items.extend(src.items);
}

fn seeded_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    migrations::migrate(&conn).unwrap();
    conn
}

fn parse_fixture(dict_names: &[String]) -> ParsedReport {
    let raw = include_str!("../../tests/fixtures/biochem_panel_pdfplumber.txt");
    let mut merged = ParsedReport::default();
    for (idx, page_text) in raw.split("\n<<<PAGE>>>\n").enumerate() {
        let page_no = (idx + 1) as i64;
        let normalized = pdf_service::normalize_pdf_text(page_text);
        let parsed = parser::parse_report(&normalized, page_no, dict_names);
        merge_parsed(&mut merged, parsed);
    }
    merged
}

fn dictionary_names(conn: &Connection) -> Vec<String> {
    let items = dict_repo::items(conn, None).unwrap();
    let mut names = Vec::new();
    for item in items {
        names.push(item.standard_name.clone());
        if let Some(a) = item.abbreviation {
            names.push(a);
        }
        for alias in item.aliases {
            names.push(alias);
        }
    }
    names
}

#[test]
fn biochem_panel_fixture_parses_and_matches_completely() {
    let conn = seeded_db();
    let names = dictionary_names(&conn);
    let report = parse_fixture(&names);

    // 报告头
    assert_eq!(report.hospital.as_deref(), Some("河南省人民医院"));
    assert_eq!(report.exam_date.as_deref(), Some("2026-12-12 08:18:00"));
    assert_eq!(report.report_type, None, "多组合报告不推断为单一细分类型");

    // 数量：4 页共 32 项，且无页脚/重影垃圾项
    assert_eq!(
        report.items.len(),
        32,
        "实际解析：{:?}",
        report
            .items
            .iter()
            .map(|i| (i.code.as_deref(), i.name.as_str(), i.result_text.as_str()))
            .collect::<Vec<_>>()
    );
    assert!(
        report
            .items
            .iter()
            .all(|i| !i.name.contains("兵团") && !i.name.contains("互认")),
        "页脚噪声行不得成为候选项目"
    );

    let find = |code: &str| {
        report
            .items
            .iter()
            .find(|i| i.code.as_deref() == Some(code))
            .unwrap_or_else(|| panic!("缺少代号 {code} 的项目"))
    };

    // 15 项 (9-HR)：结果必须是真实数值，名称不含 '*' / '(9-HR)'
    let alt = find("ALT");
    assert_eq!(alt.name, "丙氨酸氨基转移酶");
    assert_eq!(alt.result_text, "15.1");
    assert_eq!(alt.abnormal_status, "normal");

    let ast = find("AST");
    assert_eq!(ast.result_text, "15.9");
    assert_eq!(ast.abnormal_status, "normal");

    let tp = find("TP");
    assert_eq!(tp.name, "总蛋白");
    assert_eq!(tp.result_text, "69.97");
    assert_eq!(tp.abnormal_status, "normal");

    let alp = find("ALP");
    assert_eq!(alp.name, "碱性磷酸酶");
    assert_eq!(alp.result_text, "91.6");

    let ggt = find("GGT");
    assert_eq!(ggt.name, "谷氨酰转肽酶");
    assert_eq!(ggt.result_text, "13.2");

    let ldl = find("LDL-C");
    assert_eq!(ldl.name, "低密度脂蛋白胆固醇");
    assert_eq!(ldl.result_text, "2.296");
    assert_eq!((ldl.ref_min, ldl.ref_max), (None, None));
    assert_eq!(ldl.abnormal_status, "unknown");
    assert!(ldl
        .ref_text
        .as_deref()
        .unwrap_or("")
        .contains("超高危人群<1.4"));

    // 非HDL-C：独立成项，未与 HDL-C 混淆
    let non_hdl = find("非HDL-C");
    assert_eq!(non_hdl.name, "非高密度脂蛋白胆固醇");
    assert_eq!(non_hdl.result_text, "2.829");
    assert_eq!(non_hdl.unit.as_deref(), Some("mmol/L"));
    assert_eq!(non_hdl.abnormal_status, "unknown");

    // A/G 白球比
    let ratio = find("A/G");
    assert_eq!(ratio.name, "白球比");
    assert_eq!(ratio.result_text, "1.8");
    assert_eq!((ratio.ref_min, ratio.ref_max), (Some(1.2), Some(2.3)));
    assert_eq!(ratio.abnormal_status, "normal");

    // AG 阴离子间隙（3.90↓ 贴箭头）
    let ag = find("AG");
    assert_eq!(ag.name, "阴离子间隙");
    assert_eq!(ag.result_text, "3.90");
    assert_eq!(ag.abnormal_status, "low");

    // Ca(校正) 校正钙
    let ca_corr = find("Ca(校正)");
    assert_eq!(ca_corr.name, "校正钙");
    assert_eq!(ca_corr.result_text, "2.31");
    assert_eq!(ca_corr.abnormal_status, "unknown");

    // 胱抑素C / RBP / OSM / eGFR
    let cysc = find("Cysc");
    assert_eq!(cysc.name, "胱抑素C");
    assert_eq!(cysc.result_text, "1.138");
    assert_eq!(cysc.unit.as_deref(), Some("mg/L"));
    assert_eq!(cysc.abnormal_status, "high");

    assert_eq!(find("RBP").unit.as_deref(), Some("mg/L"));
    assert_eq!(find("OSM").unit.as_deref(), Some("mOsm/L"));
    let egfr = find("eGFR");
    assert_eq!(egfr.name, "肾小球滤过率");
    assert_eq!(egfr.result_text, "75.93");
    assert_eq!(egfr.abnormal_status, "low");

    // 异常判定：仅 5 项异常（氯/肌酐/胱抑素C 偏高，阴离子间隙/eGFR 偏低），3 项未判定
    let abnormal: Vec<(String, String)> = report
        .items
        .iter()
        .filter(|i| matches!(i.abnormal_status.as_str(), "high" | "low" | "abnormal"))
        .map(|i| (i.name.clone(), i.abnormal_status.clone()))
        .collect();
    assert_eq!(
        abnormal,
        vec![
            ("氯".to_string(), "high".to_string()),
            ("肌酐".to_string(), "high".to_string()),
            ("胱抑素C".to_string(), "high".to_string()),
            ("阴离子间隙".to_string(), "low".to_string()),
            ("肾小球滤过率".to_string(), "low".to_string()),
        ]
    );
    let unknown_count = report
        .items
        .iter()
        .filter(|i| i.abnormal_status == "unknown")
        .count();
    assert_eq!(unknown_count, 3, "LDL-C / 非HDL-C / 校正钙 未判定");

    // 字典匹配：32/32 全部命中，且非HDL-C 不会挂到 HDL-C
    let mut matched = 0;
    let mut ids: Vec<(String, Option<String>)> = Vec::new();
    for item in &report.items {
        let id = dict_repo::match_item(&conn, &item.name, item.code.as_deref(), None).unwrap();
        if id.is_some() {
            matched += 1;
        }
        ids.push((item.name.clone(), id));
    }
    assert_eq!(matched, 32, "补齐 v11 字典后应 32/32 命中：{:?}", ids);
    let id_of = |name: &str| {
        ids.iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, id)| id.clone())
    };
    assert_eq!(id_of("非高密度脂蛋白胆固醇").as_deref(), Some("item_NON_HDL"));
    assert_eq!(id_of("高密度脂蛋白胆固醇").as_deref(), Some("item_HDL"));
    assert_eq!(id_of("白球比").as_deref(), Some("item_AG_RATIO"));
    assert_eq!(id_of("阴离子间隙").as_deref(), Some("item_AG"));
    assert_eq!(id_of("校正钙").as_deref(), Some("item_CA_CORR"));
    assert_eq!(id_of("胱抑素C").as_deref(), Some("item_CYSC"));
    assert_eq!(id_of("肾小球滤过率").as_deref(), Some("item_EGFR"));
    assert_eq!(id_of("血晶体渗透压").as_deref(), Some("item_OSM"));
}

#[test]
fn match_item_normalizes_marks_and_parenthetical_notes() {
    let conn = seeded_db();
    // 名称带 * 前缀、括号免费标记时仍能命中
    let alt = dict_repo::match_item(&conn, "*丙氨酸氨基转移酶", None, None).unwrap();
    assert_eq!(alt.as_deref(), Some("item_ALT"));
    let ag = dict_repo::match_item(&conn, "阴离子间隙(免费)", None, None).unwrap();
    assert_eq!(ag.as_deref(), Some("item_AG"));
    // 代号 Ca(校正) 只能命中校正钙，不能降级命中钙
    let ca = dict_repo::match_item(&conn, "校正钙", Some("Ca(校正)"), None).unwrap();
    assert_eq!(ca.as_deref(), Some("item_CA_CORR"));
}

#[test]
fn confirming_candidate_item_does_not_block_auto_rematch() {
    let conn = seeded_db();
    let now = 1i64;
    conn.execute(
        "INSERT INTO family_member (id, name, gender, created_at, updated_at)
         VALUES ('m1', '测试', 'unknown', 1, 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO report_candidate
         (id, member_id, report_name, report_type, ocr_engine, status, created_at, updated_at)
         VALUES ('c1', 'm1', '11111', '检验报告', 'pdfplumber', 'reviewing', ?1, ?1)",
        [now],
    )
    .unwrap();
    let cid: String = conn
        .query_row(
            "SELECT id FROM report_candidate WHERE member_id = 'm1' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();

    // 写入一条“导入时字典还没有”的候选（先造一个不存在的字典项名称）
    let item_id = cand_repo::add_item(
        &conn,
        &cid,
        &CandidateItemInput {
            item_name: "未收录项目".to_string(),
            item_code: None,
            result_text: "1.0".to_string(),
            abnormal_status: None,
            unit: None,
            reference_min: None,
            reference_max: None,
            reference_text: None,
            page_no: Some(1),
            remark: None,
            dictionary_item_id: None,
        },
        1,
        0.8,
        None,
    )
    .unwrap();
    assert_eq!(
        cand_repo::rematch_unmatched_items(&conn, &cid).unwrap(),
        0,
        "字典缺失时匹配不到"
    );

    // 用户勾选“确认”：不得置 edited = 1
    cand_repo::set_confirmed(&conn, &item_id, true).unwrap();
    let (edited, confirmed): (i64, i64) = conn
        .query_row(
            "SELECT edited, confirmed FROM report_candidate_item WHERE id = ?1",
            [&item_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((edited, confirmed), (0, 1));

    // 字典补充同名项目后，自动重匹配仍能补上 standard_item_id
    let created = dict_repo::create_item(
        &conn,
        &health_trace_lib::models::ExamItemInput {
            category_id: "cat_other".to_string(),
            standard_name: "未收录项目".to_string(),
            english_name: None,
            abbreviation: None,
            aliases: vec![],
            default_unit: None,
            default_reference_text: None,
            default_reference_min: None,
            default_reference_max: None,
            result_type: None,
            description: None,
            sort_order: None,
        },
    )
    .unwrap();
    assert_eq!(
        cand_repo::rematch_unmatched_items(&conn, &cid).unwrap(),
        1,
        "确认过的行仍应被自动重匹配"
    );
    let standard_id: Option<String> = conn
        .query_row(
            "SELECT standard_item_id FROM report_candidate_item WHERE id = ?1",
            [&item_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(standard_id.as_deref(), Some(created.id.as_str()));
}
