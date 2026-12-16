//! 数据库迁移：以版本号递增，迁移记录写入 `schema_migrations`。
//!
//! 严禁在迁移中改动医疗结果数据；仅允许建表、建索引、写入公共字典（检测项目分类/项目）
//! 以及对枚举字段做口径归一化（如报告类型收敛为五类）。

use crate::errors::{AppError, AppResult};
use crate::utils;
use rusqlite::{Connection, OptionalExtension};

/// 当前代码期望的数据库结构版本。
pub const SCHEMA_VERSION: i64 = 12;

pub fn migrate(conn: &Connection) -> AppResult<i64> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )?;
    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    if current < 1 {
        let tx = conn.unchecked_transaction()?;
        apply_v1(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    if current < 2 {
        let tx = conn.unchecked_transaction()?;
        apply_v2(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (2, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    if current < 3 {
        let tx = conn.unchecked_transaction()?;
        apply_v3(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (3, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    if current < 4 {
        let tx = conn.unchecked_transaction()?;
        apply_v4(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (4, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    if current < 5 {
        let tx = conn.unchecked_transaction()?;
        apply_v5(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (5, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    if current < 6 {
        let tx = conn.unchecked_transaction()?;
        apply_v6(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (6, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    if current > SCHEMA_VERSION {
        return Err(AppError::internal(format!(
            "数据库结构版本（{current}）高于当前程序支持的版本（{SCHEMA_VERSION}），请升级程序。"
        )));
    }

    if current < 7 {
        apply_v7(conn)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (7, ?1)",
            [utils::now_ms()],
        )?;
    }

    if current < 8 {
        let tx = conn.unchecked_transaction()?;
        apply_v8(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (8, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    if current < 9 {
        let tx = conn.unchecked_transaction()?;
        apply_v9(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (9, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    if current < 10 {
        let tx = conn.unchecked_transaction()?;
        apply_v10(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (10, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    if current < 11 {
        let tx = conn.unchecked_transaction()?;
        apply_v11(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (11, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    if current < 12 {
        let tx = conn.unchecked_transaction()?;
        apply_v12(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (12, ?1)",
            [utils::now_ms()],
        )?;
        tx.commit()?;
    }

    let latest: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    Ok(latest)
}

fn apply_v1(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(V1_SCHEMA)?;
    seed_dictionary(conn)?;
    seed_config(conn)?;
    Ok(())
}

const V1_SCHEMA: &str = r#"
-- 家庭成员
CREATE TABLE family_member (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL,
    gender         TEXT NOT NULL DEFAULT 'unknown',
    birthday       TEXT,
    height         REAL,
    weight         REAL,
    blood_type     TEXT,
    avatar_file_id TEXT,
    remark         TEXT,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);

-- 报告文件（密文元数据；encrypted_path 为相对 vault 目录的文件名）
CREATE TABLE report_file (
    id                  TEXT PRIMARY KEY,
    report_id           TEXT NOT NULL,
    original_filename   TEXT NOT NULL,
    encrypted_path      TEXT NOT NULL,
    encrypted_file_hash TEXT NOT NULL,
    file_type           TEXT NOT NULL,
    file_size           INTEGER NOT NULL,
    encryption_version  TEXT NOT NULL,
    created_at          INTEGER NOT NULL,
    FOREIGN KEY (report_id) REFERENCES medical_report (id) ON DELETE CASCADE
);

-- 医疗报告主表
CREATE TABLE medical_report (
    id               TEXT PRIMARY KEY,
    member_id        TEXT NOT NULL,
    report_name      TEXT NOT NULL,
    hospital_name    TEXT,
    report_type      TEXT,
    examination_date TEXT,
    report_file_id   TEXT,
    import_status    TEXT NOT NULL DEFAULT 'pending',
    review_status    TEXT NOT NULL DEFAULT 'draft',
    remark           TEXT,
    file_hash        TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    FOREIGN KEY (member_id) REFERENCES family_member (id) ON DELETE RESTRICT
);

CREATE INDEX idx_report_member ON medical_report (member_id, examination_date DESC);
CREATE INDEX idx_report_date ON medical_report (examination_date DESC);
CREATE INDEX idx_report_hospital ON medical_report (hospital_name);
CREATE UNIQUE INDEX idx_report_dedup ON medical_report (member_id, file_hash) WHERE file_hash IS NOT NULL;

-- 检测项目分类
CREATE TABLE examination_category (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE,
    parent_id  TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

-- 检测项目字典（aliases 为逗号分隔的同义词）
CREATE TABLE examination_item (
    id                     TEXT PRIMARY KEY,
    category_id            TEXT NOT NULL,
    standard_name          TEXT NOT NULL,
    english_name           TEXT,
    abbreviation           TEXT,
    aliases                TEXT,
    default_unit           TEXT,
    default_reference_text TEXT,
    default_reference_min  REAL,
    default_reference_max  REAL,
    result_type            TEXT NOT NULL DEFAULT 'numeric',
    description            TEXT,
    created_at             INTEGER NOT NULL,
    FOREIGN KEY (category_id) REFERENCES examination_category (id) ON DELETE RESTRICT
);

CREATE INDEX idx_item_category ON examination_item (category_id);
CREATE INDEX idx_item_name ON examination_item (standard_name);

-- 正式检测结果（只能由“复核确认”流程写入）
CREATE TABLE examination_result (
    id                 TEXT PRIMARY KEY,
    member_id          TEXT NOT NULL,
    report_id          TEXT NOT NULL,
    item_id            TEXT,
    original_item_name TEXT NOT NULL,
    result_value       REAL,
    result_text        TEXT NOT NULL,
    unit               TEXT,
    reference_min      REAL,
    reference_max      REAL,
    reference_text     TEXT,
    abnormal_status    TEXT NOT NULL DEFAULT 'unknown',
    detection_method   TEXT,
    test_date          TEXT,
    review_status      TEXT NOT NULL DEFAULT 'confirmed',
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL,
    FOREIGN KEY (report_id) REFERENCES medical_report (id) ON DELETE CASCADE,
    FOREIGN KEY (member_id) REFERENCES family_member (id) ON DELETE CASCADE
);

CREATE INDEX idx_result_report ON examination_result (report_id);
CREATE INDEX idx_result_member_item ON examination_result (member_id, item_id, test_date);
CREATE INDEX idx_result_abnormal ON examination_result (member_id, abnormal_status);

-- 导入任务
CREATE TABLE report_import_job (
    id              TEXT PRIMARY KEY,
    member_id       TEXT NOT NULL,
    source_filename TEXT NOT NULL,
    file_type       TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'queued',
    progress        INTEGER NOT NULL DEFAULT 0,
    engine          TEXT NOT NULL DEFAULT 'pending',
    error_message   TEXT,
    candidate_id    TEXT,
    report_id       TEXT,
    encrypted_path  TEXT,
    raw_text        TEXT,
    source_hash     TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    FOREIGN KEY (member_id) REFERENCES family_member (id) ON DELETE CASCADE
);

CREATE INDEX idx_job_member ON report_import_job (member_id, created_at DESC);

-- OCR 候选报告头
CREATE TABLE report_candidate (
    id               TEXT PRIMARY KEY,
    member_id        TEXT NOT NULL,
    job_id           TEXT,
    report_name      TEXT NOT NULL,
    hospital_name    TEXT,
    report_type      TEXT,
    examination_date TEXT,
    page_count       INTEGER NOT NULL DEFAULT 1,
    ocr_engine       TEXT NOT NULL,
    status           TEXT NOT NULL DEFAULT 'reviewing',
    raw_text         TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    FOREIGN KEY (member_id) REFERENCES family_member (id) ON DELETE CASCADE
);

CREATE INDEX idx_candidate_member ON report_candidate (member_id, created_at DESC);

-- OCR 候选检测项目（与正式结果严格隔离）
CREATE TABLE report_candidate_item (
    id               TEXT PRIMARY KEY,
    candidate_id     TEXT NOT NULL,
    seq              INTEGER NOT NULL,
    page_no          INTEGER NOT NULL DEFAULT 1,
    raw_text         TEXT,
    item_name        TEXT NOT NULL,
    item_code        TEXT,
    standard_item_id TEXT,
    result_text      TEXT NOT NULL DEFAULT '',
    result_value     REAL,
    unit             TEXT,
    reference_min    REAL,
    reference_max    REAL,
    reference_text   TEXT,
    abnormal_status  TEXT NOT NULL DEFAULT 'unknown',
    confidence       REAL NOT NULL DEFAULT 0,
    edited           INTEGER NOT NULL DEFAULT 0,
    confirmed        INTEGER NOT NULL DEFAULT 0,
    remark           TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    FOREIGN KEY (candidate_id) REFERENCES report_candidate (id) ON DELETE CASCADE
);

CREATE INDEX idx_candidate_item ON report_candidate_item (candidate_id, seq);

-- 健康提醒
CREATE TABLE health_reminder (
    id          TEXT PRIMARY KEY,
    member_id   TEXT,
    title       TEXT NOT NULL,
    remind_date TEXT,
    content     TEXT,
    status      TEXT NOT NULL DEFAULT 'pending',
    created_at  INTEGER NOT NULL,
    FOREIGN KEY (member_id) REFERENCES family_member (id) ON DELETE CASCADE
);

-- 备份记录
CREATE TABLE backup_record (
    id             TEXT PRIMARY KEY,
    file_name      TEXT NOT NULL,
    file_path      TEXT NOT NULL,
    size           INTEGER NOT NULL,
    sha256         TEXT NOT NULL,
    includes_files INTEGER NOT NULL DEFAULT 1,
    report_count   INTEGER NOT NULL DEFAULT 0,
    file_count     INTEGER NOT NULL DEFAULT 0,
    status         TEXT NOT NULL DEFAULT 'success',
    created_at     INTEGER NOT NULL
);

-- 非敏感配置（禁止存放密码、密钥或可直接解密数据的秘密）
CREATE TABLE system_config (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
"#;

fn seed_config(conn: &Connection) -> AppResult<()> {
    let now = utils::now_ms();
    let rows = [
        ("auto_lock_minutes", "15"),
        ("backup_dir", ""),
        ("confidentiality_notice_accepted", "1"),
    ];
    for (k, v) in rows {
        conn.execute(
            "INSERT OR IGNORE INTO system_config (key, value, updated_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![k, v, now],
        )?;
    }
    Ok(())
}

/// 公共检测项目字典（通用参考数据，不含任何个人医疗信息）。
fn seed_dictionary(conn: &Connection) -> AppResult<()> {
    let now = utils::now_ms();
    let categories: [(&str, &str, i64); 9] = [
        ("cat_cbc", "血常规", 10),
        ("cat_urine", "尿常规", 20),
        ("cat_liver", "肝功能", 30),
        ("cat_kidney", "肾功能", 40),
        ("cat_lipid", "血脂", 50),
        ("cat_glucose", "血糖", 60),
        ("cat_electrolyte", "电解质", 70),
        ("cat_imaging", "影像检查", 80),
        ("cat_other", "其他检查", 90),
    ];
    for (id, name, order) in categories {
        conn.execute(
            "INSERT OR IGNORE INTO examination_category (id, name, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![id, name, order, now],
        )?;
    }

    // (id, category_id, 标准名, 英文名, 缩写, 同义词, 默认单位, 结果类型)
    let items: [(&str, &str, &str, &str, &str, &str, &str, &str); 24] = [
        ("item_ALT", "cat_liver", "谷丙转氨酶", "Alanine aminotransferase", "ALT", "谷丙转氨酶,丙氨酸氨基转移酶,ALT,GPT", "U/L", "numeric"),
        ("item_AST", "cat_liver", "谷草转氨酶", "Aspartate aminotransferase", "AST", "谷草转氨酶,天门冬氨酸氨基转移酶,AST,GOT", "U/L", "numeric"),
        ("item_ALB", "cat_liver", "白蛋白", "Albumin", "ALB", "白蛋白,ALB", "g/L", "numeric"),
        ("item_GLB", "cat_liver", "球蛋白", "Globulin", "GLB", "球蛋白,GLB", "g/L", "numeric"),
        ("item_TBIL", "cat_liver", "总胆红素", "Total bilirubin", "TBIL", "总胆红素,TBIL,T-BIL", "μmol/L", "numeric"),
        ("item_DBIL", "cat_liver", "直接胆红素", "Direct bilirubin", "DBIL", "直接胆红素,DBIL,D-BIL", "μmol/L", "numeric"),
        ("item_CREA", "cat_kidney", "肌酐", "Creatinine", "CREA", "肌酐,血肌酐,CREA,Cr,SCr", "μmol/L", "numeric"),
        ("item_BUN", "cat_kidney", "尿素", "Blood urea nitrogen", "BUN", "尿素,尿素氮,BUN,UREA", "mmol/L", "numeric"),
        ("item_UA", "cat_kidney", "尿酸", "Uric acid", "UA", "尿酸,血尿酸,UA", "μmol/L", "numeric"),
        ("item_GLU", "cat_glucose", "葡萄糖", "Glucose", "GLU", "葡萄糖,空腹血糖,血糖,GLU,FPG", "mmol/L", "numeric"),
        ("item_HBA1C", "cat_glucose", "糖化血红蛋白", "Glycated hemoglobin", "HbA1c", "糖化血红蛋白,HbA1c,HBA1C", "%", "numeric"),
        ("item_TC", "cat_lipid", "总胆固醇", "Total cholesterol", "TC", "总胆固醇,胆固醇,TC,CHOL", "mmol/L", "numeric"),
        ("item_TG", "cat_lipid", "甘油三酯", "Triglyceride", "TG", "甘油三酯,甘油三脂,TG", "mmol/L", "numeric"),
        ("item_HDL", "cat_lipid", "高密度脂蛋白胆固醇", "HDL cholesterol", "HDL-C", "高密度脂蛋白,高密度脂蛋白胆固醇,HDL,HDL-C", "mmol/L", "numeric"),
        ("item_LDL", "cat_lipid", "低密度脂蛋白胆固醇", "LDL cholesterol", "LDL-C", "低密度脂蛋白,低密度脂蛋白胆固醇,LDL,LDL-C", "mmol/L", "numeric"),
        ("item_WBC", "cat_cbc", "白细胞计数", "White blood cell count", "WBC", "白细胞,白细胞计数,WBC", "10^9/L", "numeric"),
        ("item_RBC", "cat_cbc", "红细胞计数", "Red blood cell count", "RBC", "红细胞,红细胞计数,RBC", "10^12/L", "numeric"),
        ("item_HGB", "cat_cbc", "血红蛋白", "Hemoglobin", "HGB", "血红蛋白,血色素,HGB,Hb", "g/L", "numeric"),
        ("item_PLT", "cat_cbc", "血小板计数", "Platelet count", "PLT", "血小板,血小板计数,PLT", "10^9/L", "numeric"),
        ("item_HCT", "cat_cbc", "红细胞压积", "Hematocrit", "HCT", "红细胞压积,血细胞比容,HCT", "%", "numeric"),
        ("item_NEUT", "cat_cbc", "中性粒细胞百分比", "Neutrophil percentage", "NEUT%", "中性粒细胞百分比,中性粒细胞比率,NEUT,NEUT%", "%", "numeric"),
        ("item_LYMPH", "cat_cbc", "淋巴细胞百分比", "Lymphocyte percentage", "LYMPH%", "淋巴细胞百分比,淋巴细胞比率,LYMPH,LYMPH%", "%", "numeric"),
        ("item_K", "cat_electrolyte", "钾", "Potassium", "K", "钾,血钾,K", "mmol/L", "numeric"),
        ("item_NA", "cat_electrolyte", "钠", "Sodium", "NA", "钠,血钠,NA", "mmol/L", "numeric"),
    ];
    for (id, cat, name, en, abbr, aliases, unit, rtype) in items {
        conn.execute(
            "INSERT OR IGNORE INTO examination_item
             (id, category_id, standard_name, english_name, abbreviation, aliases, default_unit, result_type, description, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)",
            rusqlite::params![id, cat, name, en, abbr, aliases, unit, rtype, now],
        )?;
    }
    Ok(())
}

/// v2：补全血常规白细胞分项与尿常规全套项目（依据真实报告样例），
/// 并为已有的 NEUT%/LYMPH% 补充 `%NEUT`/`%LYMPH` 别名以兼容"代号在前"版式。
fn apply_v2(conn: &Connection) -> AppResult<()> {
    let now = utils::now_ms();

    // 兼容代号在前的版式：%NEUT / %LYMPH
    conn.execute(
        "UPDATE examination_item
         SET aliases = aliases || ',%NEUT'
         WHERE id = 'item_NEUT' AND aliases NOT LIKE '%NEUT%'",
        [],
    )?;
    conn.execute(
        "UPDATE examination_item
         SET aliases = aliases || ',%LYMPH'
         WHERE id = 'item_LYMPH' AND aliases NOT LIKE '%LYMPH%'",
        [],
    )?;

    // 血常规白细胞分项与红细胞指数（id, 分类, 标准名, 英文, 缩写, 同义词, 默认单位, 结果类型）
    let cbc_items: [(&str, &str, &str, &str, &str, &str, &str, &str); 15] = [
        ("item_NEUT_COUNT", "cat_cbc", "中性粒细胞计数", "Neutrophil count", "#NEUT", "中性粒细胞计数,#NEUT,NEUT#", "10^9/L", "numeric"),
        ("item_LYMPH_COUNT", "cat_cbc", "淋巴细胞计数", "Lymphocyte count", "#LYMPH", "淋巴细胞计数,#LYMPH,LYMPH#", "10^9/L", "numeric"),
        ("item_MONO_COUNT", "cat_cbc", "单核细胞计数", "Monocyte count", "#MONO", "单核细胞计数,#MONO,MONO#", "10^9/L", "numeric"),
        ("item_MONO_PCT", "cat_cbc", "单核细胞百分比", "Monocyte percentage", "%MONO", "单核细胞百分比,单核细胞比率,%MONO,MONO%", "%", "numeric"),
        ("item_EOS_COUNT", "cat_cbc", "嗜酸性粒细胞计数", "Eosinophil count", "#EOS", "嗜酸性粒细胞计数,嗜酸细胞计数,#EOS,EOS#", "10^9/L", "numeric"),
        ("item_EOS_PCT", "cat_cbc", "嗜酸性粒细胞百分比", "Eosinophil percentage", "%EOS", "嗜酸性粒细胞百分比,嗜酸细胞百分比,%EOS,EOS%", "%", "numeric"),
        ("item_BASO_COUNT", "cat_cbc", "嗜碱性粒细胞计数", "Basophil count", "#BASO", "嗜碱性粒细胞计数,嗜碱细胞计数,#BASO,BASO#", "10^9/L", "numeric"),
        ("item_BASO_PCT", "cat_cbc", "嗜碱性粒细胞百分比", "Basophil percentage", "%BASO", "嗜碱性粒细胞百分比,嗜碱细胞百分比,%BASO,BASO%", "%", "numeric"),
        ("item_MCV", "cat_cbc", "红细胞平均体积", "Mean corpuscular volume", "MCV", "红细胞平均体积,平均红细胞体积,MCV", "fL", "numeric"),
        ("item_MCH", "cat_cbc", "平均血红蛋白量", "Mean corpuscular hemoglobin", "MCH", "平均血红蛋白量,平均红细胞血红蛋白量,MCH", "pg", "numeric"),
        ("item_MCHC", "cat_cbc", "平均血红蛋白浓度", "Mean corpuscular hemoglobin concentration", "MCHC", "平均血红蛋白浓度,平均红细胞血红蛋白浓度,MCHC", "g/L", "numeric"),
        ("item_RDW_SD", "cat_cbc", "红细胞分布宽度SD", "Red cell distribution width-SD", "RDW-SD", "红细胞分布宽度SD,RDW-SD", "fL", "numeric"),
        ("item_RDW_CV", "cat_cbc", "红细胞分布宽度CV", "Red cell distribution width-CV", "RDW-CV", "红细胞分布宽度CV,RDW-CV", "%", "numeric"),
        ("item_NRBC_COUNT", "cat_cbc", "有核红细胞计数", "Nucleated RBC count", "NRBC#", "有核红细胞计数,NRBC#", "10^9/L", "numeric"),
        ("item_NRBC_PCT", "cat_cbc", "有核红细胞比率", "Nucleated RBC percentage", "NRBC%", "有核红细胞比率,NRBC%", "/100WBC", "numeric"),
    ];

    // 尿常规全套（外观/干化学/有形成分）
    let urine_items: [(&str, &str, &str, &str, &str, &str, &str, &str); 25] = [
        ("item_U_COL", "cat_urine", "尿颜色", "Urine color", "COL", "尿颜色,颜色,COL", "", "qualitative"),
        ("item_U_TRA", "cat_urine", "尿透明度", "Urine transparency", "TRA", "尿透明度,透明度,TRA", "", "qualitative"),
        ("item_U_SG", "cat_urine", "尿比重", "Specific gravity", "SG", "尿比重,比重,SG", "", "numeric"),
        ("item_U_PH", "cat_urine", "尿酸碱度", "Urine pH", "PH", "尿酸碱度,酸碱度,PH,pH", "", "numeric"),
        ("item_U_PRO", "cat_urine", "尿蛋白质", "Urine protein", "PRO", "尿蛋白质,蛋白质,PRO", "", "qualitative"),
        ("item_U_LEU", "cat_urine", "尿白细胞酯酶", "Leukocyte esterase", "LEU", "尿白细胞酯酶,白细胞酯酶,LEU", "", "qualitative"),
        ("item_U_BLD", "cat_urine", "尿隐血", "Occult blood", "BLD", "尿隐血,隐血,BLD", "", "qualitative"),
        ("item_U_GLU", "cat_urine", "尿糖", "Urine glucose", "GLU", "尿糖,GLU", "", "qualitative"),
        ("item_U_URO", "cat_urine", "尿胆原", "Urobilinogen", "URO", "尿胆原,URO", "", "qualitative"),
        ("item_U_BIL", "cat_urine", "尿胆红素", "Urine bilirubin", "BIL", "尿胆红素,胆红素,BIL", "", "qualitative"),
        ("item_U_NIT", "cat_urine", "尿亚硝酸盐", "Nitrite", "NIT", "尿亚硝酸盐,亚硝酸盐,NIT", "", "qualitative"),
        ("item_U_KET", "cat_urine", "尿酮体", "Ketone", "KET", "尿酮体,酮体,KET", "", "qualitative"),
        ("item_U_WBC", "cat_urine", "尿白细胞计数", "Urine WBC count", "WBC", "尿白细胞计数,白细胞计数(尿),WBC,WBC(UF)", "/ul", "numeric"),
        ("item_U_WBC_M", "cat_urine", "尿白细胞高倍视野", "Urine WBC/HPF", "WBC-M", "尿白细胞高倍视野,白细胞(高倍视野),WBC-M", "/HPF", "numeric"),
        ("item_U_RBC", "cat_urine", "尿红细胞计数", "Urine RBC count", "RBC", "尿红细胞计数,红细胞计数(尿),RBC,RBC(UF)", "/ul", "numeric"),
        ("item_U_RBC_M", "cat_urine", "尿红细胞高倍视野", "Urine RBC/HPF", "RBC-M", "尿红细胞高倍视野,红细胞(高倍视野),RBC-M", "/HPF", "numeric"),
        ("item_U_EC", "cat_urine", "尿上皮细胞计数", "Urine epithelial cell count", "EC", "尿上皮细胞计数,上皮细胞计数,EC", "/ul", "numeric"),
        ("item_U_EC_M", "cat_urine", "尿上皮细胞高倍视野", "Urine epithelial cell/HPF", "EC-M", "尿上皮细胞高倍视野,上皮细胞(高倍视野),EC-M", "/HPF", "numeric"),
        ("item_U_CAST", "cat_urine", "尿管型计数", "Urine cast count", "CAST", "尿管型计数,管型计数,CAST", "/ul", "numeric"),
        ("item_U_BACT", "cat_urine", "尿细菌计数", "Urine bacteria count", "BACT", "尿细菌计数,细菌计数,BACT", "/ul", "numeric"),
        ("item_U_SRC", "cat_urine", "尿小圆上皮细胞", "Small round epithelial cell", "SRC", "尿小圆上皮细胞,小圆上皮细胞,SRC", "/ul", "numeric"),
        ("item_U_YLC", "cat_urine", "尿类酵母细胞", "Yeast-like cell", "YLC", "尿类酵母细胞,类酵母细胞,YLC", "/ul", "numeric"),
        ("item_U_XTAL", "cat_urine", "尿结晶", "Urine crystal", "X'TAL", "尿结晶,结晶,X'TAL,XTAL", "/ul", "numeric"),
        ("item_U_MUCUS", "cat_urine", "尿粘液丝", "Mucus", "MUCUS", "尿粘液丝,粘液丝,MUCUS", "", "numeric"),
        ("item_U_COND", "cat_urine", "尿电导率", "Conductivity", "Cond.", "尿电导率,电导率,Cond.", "mS/cm", "numeric"),
    ];

    for &(id, cat, name, en, abbr, aliases, unit, rtype) in cbc_items.iter().chain(urine_items.iter()) {
        conn.execute(
            "INSERT OR IGNORE INTO examination_item
             (id, category_id, standard_name, english_name, abbreviation, aliases, default_unit, result_type, description, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)",
            rusqlite::params![id, cat, name, en, abbr, aliases, unit, rtype, now],
        )?;
    }
    Ok(())
}

/// v3：报告类型由自由文本收敛为「检验 / 影像 / 病理」三类。
/// 复用 utils::normalize_report_type，保证历史报告与 OCR 候选数据同口径，
/// 原始细分名称保留在 report_name 中，不丢失识别信息。
fn apply_v3(conn: &Connection) -> AppResult<()> {
    for table in ["medical_report", "report_candidate"] {
        let rows: Vec<(String, Option<String>)> = {
            let mut stmt = conn.prepare(&format!("SELECT id, report_type FROM {table}"))?;
            let mapped = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            let mut collected = Vec::new();
            for row in mapped {
                collected.push(row?);
            }
            collected
        };
        for (id, old_type) in rows {
            let normalized = utils::normalize_report_type(old_type.as_deref());
            conn.execute(
                &format!("UPDATE {table} SET report_type = ?1 WHERE id = ?2"),
                rusqlite::params![normalized, id],
            )?;
        }
    }
    Ok(())
}

/// v4：字典大分类维护、参考范围与单位字典化、预置通用检查项目。
fn apply_v4(conn: &Connection) -> AppResult<()> {
    if !column_exists(conn, "examination_category", "parent_id")? {
        conn.execute_batch("ALTER TABLE examination_category ADD COLUMN parent_id TEXT;")?;
    }
    if !column_exists(conn, "examination_item", "default_reference_text")? {
        conn.execute_batch("ALTER TABLE examination_item ADD COLUMN default_reference_text TEXT;")?;
    }
    if !column_exists(conn, "examination_item", "default_reference_min")? {
        conn.execute_batch("ALTER TABLE examination_item ADD COLUMN default_reference_min REAL;")?;
    }
    if !column_exists(conn, "examination_item", "default_reference_max")? {
        conn.execute_batch("ALTER TABLE examination_item ADD COLUMN default_reference_max REAL;")?;
    }

    let now = utils::now_ms();
    // 1. 初始化预置大分类
    let big_categories = [
        ("cat_group_lab", "临床检验", 10),
        ("cat_group_img", "医学影像", 20),
        ("cat_group_path", "病理诊断", 30),
        ("cat_group_other", "其他检查", 40),
    ];
    for (id, name, order) in big_categories {
        conn.execute(
            "INSERT OR IGNORE INTO examination_category (id, name, parent_id, sort_order, created_at)
             VALUES (?1, ?2, NULL, ?3, ?4)",
            rusqlite::params![id, name, order, now],
        )?;
    }

    // 2. 映射既有分类到对应大分类
    let lab_sub_cats = [
        "cat_cbc", "cat_urine", "cat_liver", "cat_kidney", "cat_lipid", "cat_glucose", "cat_electrolyte"
    ];
    for cat_id in lab_sub_cats {
        conn.execute(
            "UPDATE examination_category SET parent_id = 'cat_group_lab' WHERE id = ?1 AND (parent_id IS NULL OR parent_id = '')",
            [cat_id],
        )?;
    }
    conn.execute(
        "UPDATE examination_category SET parent_id = 'cat_group_img' WHERE id = 'cat_imaging' AND (parent_id IS NULL OR parent_id = '')",
        [],
    )?;
    conn.execute(
        "UPDATE examination_category SET parent_id = 'cat_group_other' WHERE id = 'cat_other' AND (parent_id IS NULL OR parent_id = '')",
        [],
    )?;

    // 3. 补充/预置通用检查项目（若不存在）
    let generic_items: [(&str, &str, &str, &str, &str, &str, &str, Option<f64>, Option<f64>, &str); 4] = [
        (
            "item_img_exam",
            "cat_imaging",
            "影像检查",
            "影像检查,CT平扫,CT增强,DR,X光,B超,超声检查,核磁共振,MRI",
            "qualitative",
            "通用影像检查（CT/DR/B超/MRI等）结果与所见",
            "",
            None,
            None,
            "",
        ),
        (
            "item_path_diag",
            "cat_other",
            "病理诊断",
            "病理诊断,病理检查,组织病理,细胞学诊断",
            "qualitative",
            "病理组织/细胞学诊断与分析",
            "",
            None,
            None,
            "",
        ),
        (
            "item_exam_result",
            "cat_other",
            "检查结果",
            "检查结果,检查所见,镜下所见,描述所见",
            "qualitative",
            "检查所见与结果描述",
            "",
            None,
            None,
            "",
        ),
        (
            "item_exam_conclusion",
            "cat_other",
            "检查结论",
            "检查结论,诊断提示,结论,印象,放射学表现及结论",
            "qualitative",
            "检查诊断提示与综合结论",
            "",
            None,
            None,
            "",
        ),
    ];
    for (id, cat, name, aliases, rtype, desc, unit, rmin, rmax, rtext) in generic_items {
        conn.execute(
            "INSERT OR IGNORE INTO examination_item
             (id, category_id, standard_name, english_name, abbreviation, aliases, default_unit,
              default_reference_text, default_reference_min, default_reference_max, result_type, description, created_at)
             VALUES (?1, ?2, ?3, NULL, NULL, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            rusqlite::params![
                id, cat, name, aliases,
                if unit.is_empty() { None } else { Some(unit) },
                if rtext.is_empty() { None } else { Some(rtext) },
                rmin, rmax, rtype,
                if desc.is_empty() { None } else { Some(desc) },
                now
            ],
        )?;
    }

    // 4. 补充常见生化、血常规、尿常规项目的默认参考范围和单位
    let item_refs: [(&str, &str, Option<f64>, Option<f64>, &str); 33] = [
        ("item_ALT", "U/L", Some(9.0), Some(50.0), "9-50"),
        ("item_AST", "U/L", Some(15.0), Some(40.0), "15-40"),
        ("item_ALB", "g/L", Some(40.0), Some(55.0), "40-55"),
        ("item_GLB", "g/L", Some(20.0), Some(30.0), "20-30"),
        ("item_TBIL", "μmol/L", Some(3.4), Some(17.1), "3.4-17.1"),
        ("item_DBIL", "μmol/L", Some(0.0), Some(6.8), "0-6.8"),
        ("item_CREA", "μmol/L", Some(57.0), Some(97.0), "57-97"),
        ("item_BUN", "mmol/L", Some(3.1), Some(8.0), "3.1-8.0"),
        ("item_UA", "μmol/L", Some(208.0), Some(428.0), "208-428"),
        ("item_GLU", "mmol/L", Some(3.9), Some(6.1), "3.9-6.1"),
        ("item_HBA1C", "%", Some(4.0), Some(6.0), "4.0-6.0"),
        ("item_TC", "mmol/L", Some(2.8), Some(5.17), "2.80-5.17"),
        ("item_TG", "mmol/L", Some(0.56), Some(1.70), "0.56-1.70"),
        ("item_HDL", "mmol/L", Some(1.04), Some(1.55), "1.04-1.55"),
        ("item_LDL", "mmol/L", Some(0.0), Some(3.37), "< 3.37"),
        ("item_WBC", "10^9/L", Some(3.5), Some(9.5), "3.5-9.5"),
        ("item_RBC", "10^12/L", Some(4.3), Some(5.8), "4.3-5.8"),
        ("item_HGB", "g/L", Some(130.0), Some(175.0), "130-175"),
        ("item_PLT", "10^9/L", Some(125.0), Some(350.0), "125-350"),
        ("item_HCT", "%", Some(40.0), Some(50.0), "40-50"),
        ("item_NEUT", "%", Some(40.0), Some(75.0), "40-75"),
        ("item_LYMPH", "%", Some(20.0), Some(50.0), "20-50"),
        ("item_MONO_PCT", "%", Some(3.0), Some(10.0), "3-10"),
        ("item_EOS_PCT", "%", Some(0.4), Some(8.0), "0.4-8.0"),
        ("item_BASO_PCT", "%", Some(0.0), Some(1.0), "0-1.0"),
        ("item_U_PH", "", Some(5.0), Some(8.0), "5.0-8.0"),
        ("item_U_SG", "", Some(1.005), Some(1.030), "1.005-1.030"),
        ("item_U_PRO", "", None, None, "阴性(-)"),
        ("item_U_GLU", "", None, None, "阴性(-)"),
        ("item_U_BLD", "", None, None, "阴性(-)"),
        ("item_U_LEU", "", None, None, "阴性(-)"),
        ("item_U_NIT", "", None, None, "阴性(-)"),
        ("item_U_KET", "", None, None, "阴性(-)"),
    ];

    for (item_id, unit, min, max, text) in item_refs {
        conn.execute(
            "UPDATE examination_item SET
                default_unit = CASE WHEN default_unit IS NULL OR default_unit = '' THEN ?1 ELSE default_unit END,
                default_reference_min = COALESCE(default_reference_min, ?2),
                default_reference_max = COALESCE(default_reference_max, ?3),
                default_reference_text = COALESCE(default_reference_text, ?4)
             WHERE id = ?5",
            rusqlite::params![
                if unit.is_empty() { None } else { Some(unit) },
                min, max, text, item_id
            ],
        )?;
    }

    Ok(())
}

/// v5：报告分类体系重构为四类。
///
/// 1. report_type 数据归一化：检验→数值类报告、影像→图文描述类报告、
///    病理→病理图文报告；心电图等波形图报告按关键词识别为波形图类报告。
/// 2. 字典大分类对齐四类：临床检验→数值类报告、医学影像→图文描述类报告、
///    病理诊断→病理图文报告；新增「波形图类报告」大分类及「心电图」子分类、
///    「病理检查」子分类。
/// 3. 通用项目补齐：心电图诊断、镜下所见、免疫组化；病理诊断移入病理检查子分类。
/// 4. 「其他检查」大分类保留为通用兜底（检查结果/检查结论挂在其下，任何类型可用）。
fn apply_v5(conn: &Connection) -> AppResult<()> {
    let now = utils::now_ms();

    // 1. 报告类型数据归一化（复用 utils::normalize_report_type 保证与写入路径同口径）。
    //    拼接报告名与类型后归一化：类型为空的候选（如心电图）可由报告名关键词识别。
    for table in ["medical_report", "report_candidate"] {
        let rows: Vec<(String, String, Option<String>)> = {
            let mut stmt =
                conn.prepare(&format!("SELECT id, report_name, report_type FROM {table}"))?;
            let mapped = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?;
            let mut collected = Vec::new();
            for row in mapped {
                collected.push(row?);
            }
            collected
        };
        for (id, report_name, old_type) in rows {
            let normalized = utils::normalize_report_type(Some(&format!(
                "{} {}",
                report_name,
                old_type.unwrap_or_default()
            )));
            conn.execute(
                &format!("UPDATE {table} SET report_type = ?1 WHERE id = ?2"),
                rusqlite::params![normalized, id],
            )?;
        }
    }

    // 2. 大分类改名对齐四类（cat_group_other 保留为通用兜底）。
    conn.execute(
        "UPDATE examination_category SET name = '数值类报告' WHERE id = 'cat_group_lab'",
        [],
    )?;
    conn.execute(
        "UPDATE examination_category SET name = '图文描述类报告' WHERE id = 'cat_group_img'",
        [],
    )?;
    conn.execute(
        "UPDATE examination_category SET name = '病理图文报告' WHERE id = 'cat_group_path'",
        [],
    )?;

    // 3. 新增「波形图类报告」大分类与「心电图」子分类、「病理检查」子分类。
    let new_categories = [
        ("cat_group_wave", "波形图类报告", None, 25i64),
        ("cat_ecg", "心电图", Some("cat_group_wave"), 10i64),
        ("cat_pathology", "病理检查", Some("cat_group_path"), 10i64),
    ];
    for (id, name, parent, order) in new_categories {
        conn.execute(
            "INSERT OR IGNORE INTO examination_category (id, name, parent_id, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, name, parent, order, now],
        )?;
    }

    // 4. 项目归属迁移与新增通用项目。
    //    病理诊断移入「病理检查」子分类；预置心电图诊断、镜下所见、免疫组化。
    conn.execute(
        "UPDATE OR IGNORE examination_item SET category_id = 'cat_pathology'
         WHERE id = 'item_path_diag'",
        [],
    )?;

    let new_items: [(&str, &str, &str, &str); 3] = [
        (
            "item_ecg_diag",
            "cat_ecg",
            "心电图诊断",
            "心电图诊断,心电图结论,ECG诊断,心电图的诊断",
        ),
        (
            "item_microscopy",
            "cat_pathology",
            "镜下所见",
            "镜下所见,镜下描述,显微镜下所见,组织学描述",
        ),
        (
            "item_ihc",
            "cat_pathology",
            "免疫组化",
            "免疫组化,免疫组织化学,IHC结果",
        ),
    ];
    for (id, cat, name, aliases) in new_items {
        conn.execute(
            "INSERT OR IGNORE INTO examination_item
             (id, category_id, standard_name, english_name, abbreviation, aliases, default_unit,
              default_reference_text, default_reference_min, default_reference_max, result_type,
              description, created_at)
             VALUES (?1, ?2, ?3, NULL, NULL, ?4, NULL, NULL, NULL, NULL, 'qualitative', NULL, ?5)",
            rusqlite::params![id, cat, name, aliases, now],
        )?;
    }

    Ok(())
}

/// v6：报告分类从四/旧三类改名并收敛为五类：
/// 检验报告 / 医学影像 / 功能检查 / 病理诊断 / 其他检查。
///
/// 1. report_type 数据按 normalize_report_type 归一化到新五类口径；
/// 2. 字典大分类改名对齐五类：
///    cat_group_lab→检验报告、cat_group_img→医学影像、
///    cat_group_wave→功能检查、cat_group_path→病理诊断、cat_group_other→其他检查；
/// 3. 确保「其他检查」大分类存在（旧库若缺失则补建）。
fn apply_v6(conn: &Connection) -> AppResult<()> {
    let now = utils::now_ms();

    // 1. 报告类型数据归一化（新函数同时兼容旧三类与上一轮四类）。
    for table in ["medical_report", "report_candidate"] {
        let rows: Vec<(String, String, Option<String>)> = {
            let mut stmt =
                conn.prepare(&format!("SELECT id, report_name, report_type FROM {table}"))?;
            let mapped = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?;
            let mut collected = Vec::new();
            for row in mapped {
                collected.push(row?);
            }
            collected
        };
        for (id, report_name, old_type) in rows {
            let normalized = utils::normalize_report_type(Some(&format!(
                "{} {}",
                report_name,
                old_type.unwrap_or_default()
            )));
            conn.execute(
                &format!("UPDATE {table} SET report_type = ?1 WHERE id = ?2"),
                rusqlite::params![normalized, id],
            )?;
        }
    }

    // 2. 大分类改名对齐新五类。
    let renames = [
        ("cat_group_lab", "检验报告"),
        ("cat_group_img", "医学影像"),
        ("cat_group_wave", "功能检查"),
        ("cat_group_path", "病理诊断"),
        ("cat_group_other", "其他检查"),
    ];
    for (id, name) in renames {
        // 先尝试改名；若该大分类不存在则补建（保证五类齐全）。
        let affected = conn.execute(
            "UPDATE examination_category SET name = ?1 WHERE id = ?2",
            rusqlite::params![name, id],
        )?;
        if affected == 0 {
            // v4 种子只把 cat_other 挂到 cat_group_other 下，却未创建该大分类；
            // 且 cat_other 本身名为「其他检查」，会与新大分类唯一名冲突。
            // 先把重名子分类临时改名，建好大分类后再改回。
            let conflict: Option<String> = conn
                .query_row(
                    "SELECT id FROM examination_category WHERE name = ?1 AND id != ?2 LIMIT 1",
                    rusqlite::params![name, id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(ref conflict_id) = conflict {
                conn.execute(
                    "UPDATE examination_category SET name = ?1 WHERE id = ?2",
                    rusqlite::params![format!("{name}（子分类）"), conflict_id.as_str()],
                )?;
            }
            conn.execute(
                "INSERT INTO examination_category (id, name, parent_id, sort_order, created_at)
                 VALUES (?1, ?2, NULL, ?3, ?4)",
                rusqlite::params![id, name, 40i64, now],
            )?;
            if let Some(ref conflict_id) = conflict {
                // cat_other 承载检查结果 / 检查结论，改名「通用项目」更贴切，
                // 同时避免与大分类「其他检查」同名（name 全局 UNIQUE）。
                let final_name = if conflict_id == "cat_other" {
                    "通用项目"
                } else {
                    "其他检查子分类"
                };
                conn.execute(
                    "UPDATE examination_category SET name = ?1 WHERE id = ?2",
                    rusqlite::params![final_name, conflict_id],
                )?;
            }
        }
    }

    Ok(())
}

/// v7：为 `report_candidate` 补 `report_id` 外键，使删除报告时级联清理候选数据。
///
/// 背景：候选表原先只有 `member_id → family_member` 外键，与 `medical_report` 无关联，
/// 导致删除报告后 confirmed/discarded 候选永久残留。
///
/// 实施要点：
/// 1. SQLite 不支持 ADD CONSTRAINT，必须重建表；重建前需在**事务外**关闭外键，
///    否则 DROP 旧表会经 `report_candidate_item → report_candidate` 级联清空明细。
/// 2. 仅回填能从 `report_import_job.report_id` 追溯到的历史关联；追溯不到的置 NULL
///    （待复核或已确认但 job 已被删除的历史候选），不影响其正常使用。
/// 3. `report_id` 允许 NULL：待复核候选尚未生成正式报告，不能绑定。
fn apply_v7(conn: &Connection) -> AppResult<()> {
    // 已加过则跳过（幂等）。
    if column_exists(conn, "report_candidate", "report_id")? {
        return Ok(());
    }

    // 重建表必须在事务外关闭外键，且事务结束后恢复。
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;

    let rebuild = (|| -> AppResult<()> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE report_candidate_new (
                id               TEXT PRIMARY KEY,
                member_id        TEXT NOT NULL,
                job_id           TEXT,
                report_id        TEXT,
                report_name      TEXT NOT NULL,
                hospital_name    TEXT,
                report_type      TEXT,
                examination_date TEXT,
                page_count       INTEGER NOT NULL DEFAULT 1,
                ocr_engine       TEXT NOT NULL,
                status           TEXT NOT NULL DEFAULT 'reviewing',
                raw_text         TEXT,
                created_at       INTEGER NOT NULL,
                updated_at       INTEGER NOT NULL,
                FOREIGN KEY (member_id) REFERENCES family_member (id) ON DELETE CASCADE,
                FOREIGN KEY (report_id) REFERENCES medical_report (id) ON DELETE CASCADE
             );",
        )?;

        // 回填：仅当 job 关联的正式报告仍存在时绑定，否则置 NULL。
        // 老库/测试夹具可能缺列或缺表，逐列判断后动态拼接，缺失列用默认值。
        let col = |name: &str, fallback: &str| -> String {
            if column_exists(conn, "report_candidate", name).unwrap_or(false) {
                format!("c.{name}")
            } else {
                fallback.to_string()
            }
        };
        let report_expr = if conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='report_import_job')",
                [],
                |row| row.get::<_, i64>(0),
            )? == 1
        {
            "(SELECT j.report_id FROM report_import_job j
              JOIN medical_report r ON r.id = j.report_id
              WHERE j.candidate_id = c.id AND j.report_id IS NOT NULL LIMIT 1)"
        } else {
            "NULL"
        };
        let job_expr = col("job_id", "NULL");
        let name_expr = col("report_name", "''");
        let hospital_expr = col("hospital_name", "NULL");
        let type_expr = col("report_type", "NULL");
        let date_expr = col("examination_date", "NULL");
        let page_expr = col("page_count", "1");
        let engine_expr = col("ocr_engine", "''");
        let status_expr = col("status", "'reviewing'");
        let raw_expr = col("raw_text", "NULL");
        let created_expr = col("created_at", "0");
        let updated_expr = col("updated_at", "0");
        tx.execute_batch(&format!(
            "INSERT INTO report_candidate_new
                (id, member_id, job_id, report_id, report_name, hospital_name, report_type,
                 examination_date, page_count, ocr_engine, status, raw_text, created_at, updated_at)
             SELECT c.id, c.member_id, {job_expr}, {report_expr},
                    {name_expr}, {hospital_expr}, {type_expr}, {date_expr},
                    {page_expr}, {engine_expr}, {status_expr}, {raw_expr},
                    {created_expr}, {updated_expr}
             FROM report_candidate c;"
        ))?;

        tx.execute_batch(
            "DROP TABLE report_candidate;
             ALTER TABLE report_candidate_new RENAME TO report_candidate;
             CREATE INDEX IF NOT EXISTS idx_candidate_member
                ON report_candidate (member_id, created_at DESC);
             CREATE INDEX IF NOT EXISTS idx_candidate_report
                ON report_candidate (report_id);",
        )?;
        tx.commit()?;
        Ok(())
    })();

    // 无论成功失败都恢复外键约束，避免连接处于弱约束状态。
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    rebuild
}

/// v8：一次性清理历史遗留的孤儿候选数据。
///
/// v7 补齐了 `report_candidate.report_id` 外键，此后删报告会自动级联。
/// 但 v7 之前产生的残留无法自动回收，本迁移做一次性清理，规则严格限定：
/// 1. 孤儿明细：`candidate_id` 已不存在的 `report_candidate_item`；
/// 2. 已确认但报告已不存在的候选（`status='confirmed'` 且 `report_id IS NULL`
///    或 `report_id` 指向的报告不存在）；
/// 3. 已丢弃的候选（`status='discarded'`）。
///
/// **绝不触碰 `status='reviewing'`**：那是用户待复核的工作队列。
fn apply_v8(conn: &Connection) -> AppResult<()> {
    // 极老库/测试夹具可能缺表，缺则跳过对应清理。
    let has = |name: &str| -> bool {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [name],
            |row| row.get::<_, i64>(0),
        )
        .unwrap_or(0)
            == 1
    };
    let has_item = has("report_candidate_item");
    let has_cand = has("report_candidate");
    if !has_cand {
        return Ok(());
    }
    // report_id 由 v7 引入；夹具或异常库可能缺失，缺则仅做孤儿明细清理。
    let has_report_id = column_exists(conn, "report_candidate", "report_id").unwrap_or(false);

    // 1. 孤儿明细：父候选已不存在（正常情况下外键应已阻止，此处兜底历史脏数据）。
    if has_item {
        conn.execute(
            "DELETE FROM report_candidate_item
             WHERE candidate_id NOT IN (SELECT id FROM report_candidate)",
            [],
        )?;
    }

    // 2. 已确认但报告已不存在的候选：先删明细，再删候选。
    if has_report_id {
        if has_item {
            conn.execute(
                "DELETE FROM report_candidate_item WHERE candidate_id IN (
                    SELECT c.id FROM report_candidate c
                    WHERE c.status = 'confirmed'
                      AND (c.report_id IS NULL
                           OR NOT EXISTS (SELECT 1 FROM medical_report r WHERE r.id = c.report_id))
                 )",
                [],
            )?;
        }
        conn.execute(
            "DELETE FROM report_candidate
             WHERE status = 'confirmed'
               AND (report_id IS NULL
                    OR NOT EXISTS (SELECT 1 FROM medical_report r WHERE r.id = report_id))",
            [],
        )?;
    }

    // 3. 已丢弃的候选（用户明确丢弃过，无保留价值）。
    if has_item {
        conn.execute(
            "DELETE FROM report_candidate_item WHERE candidate_id IN (
                SELECT id FROM report_candidate WHERE status = 'discarded'
             )",
            [],
        )?;
    }
    conn.execute("DELETE FROM report_candidate WHERE status = 'discarded'", [])?;

    Ok(())
}

/// v9：报告增加显式「所属子分类」。
///
/// 背景：分类此前只存在于 `examination_item.category_id`，报告的分类名由结果行 JOIN 派生，
/// 既不能人工指定，也无法在报告层面关联到新建子类。本迁移：
/// 1. 增加 `medical_report.category_id`（可空，外键指向字典分类，删分类时置空）；
/// 2. 用历史结果行所属的字典项目分类回填，多数票决定，避免改写既有结果数据；
/// 3. 老库/测试夹具缺表时跳过回填，不阻塞升级。
fn apply_v9(conn: &Connection) -> AppResult<()> {
    if column_exists(conn, "medical_report", "category_id")? {
        return Ok(());
    }

    let table_exists = |name: &str| -> AppResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [name],
            |row| row.get::<_, i64>(0),
        )? == 1)
    };

    // 极老库/测试夹具可能没有字典分类表，此时退化为无外键列，避免 ALTER 失败。
    let with_fk = table_exists("examination_category")?;
    let add_column = if with_fk {
        "ALTER TABLE medical_report ADD COLUMN category_id TEXT
         REFERENCES examination_category (id) ON DELETE SET NULL"
    } else {
        "ALTER TABLE medical_report ADD COLUMN category_id TEXT"
    };
    conn.execute(add_column, [])?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_report_category ON medical_report (category_id)",
        [],
    )?;

    if table_exists("examination_result")? && table_exists("examination_item")? {
        conn.execute(
            "UPDATE medical_report
             SET category_id = (
                 SELECT i.category_id
                 FROM examination_result e
                 JOIN examination_item i ON i.id = e.item_id
                 WHERE e.report_id = medical_report.id AND i.category_id IS NOT NULL
                 GROUP BY i.category_id
                 ORDER BY COUNT(*) DESC, i.category_id ASC
                 LIMIT 1
             )
             WHERE EXISTS (
                 SELECT 1 FROM examination_result e
                 JOIN examination_item i ON i.id = e.item_id
                 WHERE e.report_id = medical_report.id AND i.category_id IS NOT NULL
             )",
            [],
        )?;
    }
    Ok(())
}

/// v10：为检测项目增加分类内排序号。
///
/// 只在 `examination_item` 上加字段，不改变业务结果数据；历史项目按现有插入顺序
/// 在同一分类内以 10/20/30... 回填，保证升级后导出顺序与旧版尽量一致。
fn apply_v10(conn: &Connection) -> AppResult<()> {
    let table_exists = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='examination_item')",
        [],
        |row| row.get::<_, i64>(0),
    )? == 1;
    if !table_exists {
        return Ok(());
    }
    if !column_exists(conn, "examination_item", "sort_order")? {
        conn.execute_batch(
            "ALTER TABLE examination_item ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;",
        )?;
    }
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_item_sort ON examination_item (category_id, sort_order);",
    )?;
    conn.execute(
        "UPDATE examination_item
         SET sort_order = (
             SELECT (COUNT(*) + 1) * 10
             FROM examination_item i2
             WHERE i2.category_id = examination_item.category_id
               AND i2.rowid < examination_item.rowid
         )
         WHERE sort_order = 0",
        [],
    )?;
    Ok(())
}

/// v11：补齐常见生化/电解质/肾功能/血脂组合报告的内置字典项目。
///
/// 背景：真实组合报告（肝功八项、血脂四项、肾功+电解质、血糖、渗透压等）中的
/// 总蛋白、间接胆红素、碱性磷酸酶、谷氨酰转肽酶、白球比、非HDL-C、氯/钙/校正钙/磷/
/// 二氧化碳/阴离子间隙、视黄醇结合蛋白、胱抑素C、肾小球滤过率、血晶体渗透压
/// 等不在旧内置字典中，解析正确也匹配不到。
///
/// 约定：
/// - 只补公共字典数据，不触碰任何个人报告/结果/候选数据；
/// - 按 ID 与标准名双重去重，已存在（含用户自建）则跳过，不覆盖用户维护内容；
/// - 极老夹具库缺少字典列/分类时跳过，不阻塞升级。
fn apply_v11(conn: &Connection) -> AppResult<()> {
    let table_exists = |name: &str| -> AppResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [name],
            |row| row.get::<_, i64>(0),
        )? == 1)
    };
    if !table_exists("examination_item")? || !table_exists("examination_category")? {
        return Ok(());
    }
    for col in [
        "category_id",
        "standard_name",
        "english_name",
        "abbreviation",
        "aliases",
        "default_unit",
        "default_reference_text",
        "default_reference_min",
        "default_reference_max",
        "result_type",
        "description",
        "sort_order",
    ] {
        if !column_exists(conn, "examination_item", col)? {
            return Ok(());
        }
    }

    // (id, category_id, standard_name, abbreviation, aliases, default_unit,
    //  default_reference_text, ref_min, ref_max, sort_order)
    type SeedItem = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        Option<f64>,
        Option<f64>,
        i64,
    );
    const TIERS_NON_HDL: &str =
        "健康人群<4.2；中高危人群<3.4；极高危人群<2.6；超高危人群<2.2";
    let seeds: &[SeedItem] = &[
        // 肝功能
        ("item_TP", "cat_liver", "总蛋白", "TP", "总蛋白,TP", Some("g/L"), Some("65-85"), Some(65.0), Some(85.0), 410),
        ("item_IBIL", "cat_liver", "间接胆红素", "IBIL", "间接胆红素,IBIL,游离胆红素", Some("μmol/L"), Some("0-17"), Some(0.0), Some(17.0), 420),
        ("item_ALP", "cat_liver", "碱性磷酸酶", "ALP", "碱性磷酸酶,ALP", Some("U/L"), Some("45-125"), Some(45.0), Some(125.0), 430),
        ("item_GGT", "cat_liver", "谷氨酰转肽酶", "GGT", "谷氨酰转肽酶,谷氨酰转移酶,γ-谷氨酰转肽酶,GGT", Some("U/L"), Some("10-60"), Some(10.0), Some(60.0), 440),
        ("item_AG_RATIO", "cat_liver", "白球比", "A/G", "白球比,白球比例,A/G,白蛋白球蛋白比值", None, Some("1.2-2.3"), Some(1.2), Some(2.3), 450),
        // 血脂
        ("item_NON_HDL", "cat_lipid", "非高密度脂蛋白胆固醇", "非HDL-C", "非高密度脂蛋白胆固醇,非HDL-C,non-HDL-C", Some("mmol/L"), Some(TIERS_NON_HDL), None, None, 510),
        // 电解质
        ("item_CL", "cat_electrolyte", "氯", "CL", "氯,血氯,Cl,CL", Some("mmol/L"), Some("99-110"), Some(99.0), Some(110.0), 710),
        ("item_CA", "cat_electrolyte", "钙", "Ca", "钙,血钙,Ca", Some("mmol/L"), Some("2.11-2.52"), Some(2.11), Some(2.52), 720),
        ("item_CA_CORR", "cat_electrolyte", "校正钙", "Ca(校正)", "校正钙,钙(校正),Ca(校正)", Some("mmol/L"), None, None, None, 730),
        ("item_P", "cat_electrolyte", "磷", "P", "磷,血磷,无机磷,P", Some("mmol/L"), Some("0.85-1.51"), Some(0.85), Some(1.51), 740),
        ("item_CO2", "cat_electrolyte", "二氧化碳", "CO2", "二氧化碳,总二氧化碳,CO2,TCO2", Some("mmol/L"), Some("22-29"), Some(22.0), Some(29.0), 750),
        ("item_AG", "cat_electrolyte", "阴离子间隙", "AG", "阴离子间隙,AG,阴离子间隙(免费)", Some("mmol/L"), Some("8-16"), Some(8.0), Some(16.0), 760),
        // 肾功能 / 相关
        ("item_RBP", "cat_kidney", "视黄醇结合蛋白", "RBP", "视黄醇结合蛋白,RBP", Some("mg/L"), Some("25-70"), Some(25.0), Some(70.0), 440),
        ("item_CYSC", "cat_kidney", "胱抑素C", "CysC", "胱抑素C,胱抑素,CysC", Some("mg/L"), Some("0.55-1.05"), Some(0.55), Some(1.05), 450),
        ("item_EGFR", "cat_kidney", "肾小球滤过率", "eGFR", "肾小球滤过率,eGFR,估算肾小球滤过率", Some("ml/min"), Some("90-125"), Some(90.0), Some(125.0), 460),
        // 其他检查
        ("item_OSM", "cat_other", "血晶体渗透压", "OSM", "血晶体渗透压,晶体渗透压,血浆渗透压,OSM", Some("mOsm/L"), Some("280-320"), Some(280.0), Some(320.0), 510),
    ];

    let now = utils::now_ms();
    for (id, category_id, standard_name, abbreviation, aliases, unit, ref_text, ref_min, ref_max, sort_order) in seeds {
        let id_taken: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM examination_item WHERE id = ?1)",
            [id],
            |row| row.get::<_, i64>(0),
        )? == 1;
        let name_taken: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM examination_item WHERE standard_name = ?1)",
            [standard_name],
            |row| row.get::<_, i64>(0),
        )? == 1;
        if id_taken || name_taken {
            continue;
        }
        let category_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM examination_category WHERE id = ?1)",
            [category_id],
            |row| row.get::<_, i64>(0),
        )? == 1;
        if !category_exists {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO examination_item
             (id, category_id, standard_name, english_name, abbreviation, aliases, default_unit,
              default_reference_text, default_reference_min, default_reference_max,
              result_type, description, sort_order, created_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7, ?8, ?9, 'numeric', NULL, ?10, ?11)",
            rusqlite::params![
                id,
                category_id,
                standard_name,
                abbreviation,
                aliases,
                unit,
                ref_text,
                ref_min,
                ref_max,
                sort_order,
                now
            ],
        )?;
    }
    Ok(())
}

/// v12：种子化自动备份与关闭窗口行为配置，并为备份记录增加来源标记。
///
/// - 开关属于非敏感配置，存入 system_config 键值表；使用 INSERT OR IGNORE，不覆盖用户已有值。
/// - backup_record 增加 source 列（manual/auto），用于自动备份清理时只删除自动备份，
///   绝不触碰用户手动创建的备份；已有记录回填为 manual。
/// - 极老库缺少对应表时跳过对应部分，不阻塞升级。
fn apply_v12(conn: &Connection) -> AppResult<()> {
    let table_exists = |name: &str| -> AppResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [name],
            |row| row.get::<_, i64>(0),
        )? == 1)
    };

    if table_exists("system_config")? {
        let now = utils::now_ms();
        let rows = [
            ("auto_backup_mode", "off"),
            ("auto_backup_keep", "5"),
            ("auto_backup_include_files", "1"),
            ("close_behavior", "exit"),
        ];
        for (key, value) in rows {
            conn.execute(
                "INSERT OR IGNORE INTO system_config (key, value, updated_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![key, value, now],
            )?;
        }
    }

    if table_exists("backup_record")? && !column_exists(conn, "backup_record", "source")? {
        conn.execute_batch(
            "ALTER TABLE backup_record ADD COLUMN source TEXT NOT NULL DEFAULT 'manual';
             UPDATE backup_record SET source = 'manual' WHERE source IS NULL OR source = '';",
        )?;
    }
    Ok(())
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> AppResult<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name.eq_ignore_ascii_case(column) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v12_seeds_backup_and_close_config_without_overwrite() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE system_config (
                key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL
             );
             INSERT INTO system_config (key, value, updated_at) VALUES ('auto_backup_keep', '9', 1);
             CREATE TABLE backup_record (
                id TEXT PRIMARY KEY, file_path TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'success',
                created_at INTEGER NOT NULL
             );
             INSERT INTO backup_record (id, file_path, created_at) VALUES ('b1', '/tmp/old.htbak', 1);",
        )
        .unwrap();

        apply_v12(&conn).unwrap();

        let get = |key: &str| -> String {
            conn.query_row(
                "SELECT value FROM system_config WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(get("auto_backup_mode"), "off");
        assert_eq!(get("auto_backup_keep"), "9"); // 不覆盖用户已有值
        assert_eq!(get("auto_backup_include_files"), "1");
        assert_eq!(get("close_behavior"), "exit");

        let source: String = conn
            .query_row("SELECT source FROM backup_record WHERE id = 'b1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(source, "manual"); // 历史记录回填为手动
    }

    /// 模拟已有 v3 数据库升级：新列需要补齐，用户自定义分类/项目不得丢失；
    /// v5 会把旧三类报告类型归一化为新四类口径。
    #[test]
    fn migrate_v3_to_v4_preserves_user_dictionary_data() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (
                version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL
             );
             INSERT INTO schema_migrations VALUES (1, 1), (2, 1), (3, 1);
             CREATE TABLE family_member (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, gender TEXT NOT NULL DEFAULT 'unknown',
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE medical_report (
                id TEXT PRIMARY KEY, member_id TEXT NOT NULL, report_name TEXT NOT NULL,
                report_type TEXT, import_status TEXT NOT NULL DEFAULT 'pending',
                review_status TEXT NOT NULL DEFAULT 'draft',
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE report_candidate (
                id TEXT PRIMARY KEY, member_id TEXT NOT NULL, report_name TEXT NOT NULL,
                report_type TEXT, page_count INTEGER NOT NULL DEFAULT 1,
                ocr_engine TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'reviewing',
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE examination_category (
                id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE,
                sort_order INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL
             );
             CREATE TABLE examination_item (
                id TEXT PRIMARY KEY, category_id TEXT NOT NULL, standard_name TEXT NOT NULL,
                english_name TEXT, abbreviation TEXT, aliases TEXT, default_unit TEXT,
                result_type TEXT NOT NULL DEFAULT 'numeric', description TEXT,
                created_at INTEGER NOT NULL
             );
             INSERT INTO examination_category VALUES ('cat_custom', '自定义分类', 5, 1);
             INSERT INTO examination_item
               (id, category_id, standard_name, default_unit, result_type, created_at)
             VALUES ('item_custom', 'cat_custom', '自定义项目', 'mg/L', 'numeric', 1);
             INSERT INTO medical_report
               (id, member_id, report_name, report_type, created_at, updated_at)
             VALUES ('r_lab', 'm1', '血常规', '检验', 1, 1),
                    ('r_img', 'm1', '胸部CT', '影像', 1, 1),
                    ('r_path', 'm1', '胃镜活检', '病理', 1, 1);
             INSERT INTO report_candidate
               (id, member_id, report_name, report_type, ocr_engine, created_at, updated_at)
             VALUES ('c_ecg', 'm1', '心电图检查', NULL, 'test', 1, 1);",
        )
        .unwrap();

        let version = migrate(&conn).unwrap();
        assert_eq!(version, 12);

        let custom: (String, Option<String>, Option<String>, Option<f64>) = conn
            .query_row(
                "SELECT standard_name, default_unit, default_reference_text, default_reference_min
                 FROM examination_item WHERE id = 'item_custom'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(custom.0, "自定义项目");
        assert_eq!(custom.1.as_deref(), Some("mg/L"));
        assert_eq!(custom.2, None);
        assert_eq!(custom.3, None);

        let parent: Option<String> = conn
            .query_row(
                "SELECT parent_id FROM examination_category WHERE id = 'cat_custom'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(parent, None);

        // 大分类已对齐新四类口径。
        let big: String = conn
            .query_row(
                "SELECT name FROM examination_category WHERE id = 'cat_group_lab'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(big, "检验报告");

        // 报告类型数据已归一化为新四类；心电图自由文本识别为波形图类。
        let lab_type: String = conn
            .query_row("SELECT report_type FROM medical_report WHERE id = 'r_lab'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(lab_type, "检验报告");
        let img_type: String = conn
            .query_row("SELECT report_type FROM medical_report WHERE id = 'r_img'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(img_type, "医学影像");
        let path_type: String = conn
            .query_row("SELECT report_type FROM medical_report WHERE id = 'r_path'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(path_type, "病理诊断");
        let ecg_type: String = conn
            .query_row("SELECT report_type FROM report_candidate WHERE id = 'c_ecg'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ecg_type, "功能检查");
    }

    /// v7 关键验收：删除报告必须级联清空关联候选，且不误删待复核候选。
    #[test]
    fn v7_cascade_deletes_candidates_with_report() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
             INSERT INTO schema_migrations VALUES (1,1),(2,1),(3,1),(4,1),(5,1),(6,1);
             CREATE TABLE family_member (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, gender TEXT NOT NULL DEFAULT 'unknown',
                birthday TEXT, height REAL, weight REAL, blood_type TEXT, avatar_file_id TEXT,
                remark TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE medical_report (
                id TEXT PRIMARY KEY, member_id TEXT NOT NULL, report_name TEXT NOT NULL,
                hospital_name TEXT, report_type TEXT, examination_date TEXT, report_file_id TEXT,
                import_status TEXT NOT NULL DEFAULT 'pending',
                review_status TEXT NOT NULL DEFAULT 'draft', remark TEXT, file_hash TEXT,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE report_candidate (
                id TEXT PRIMARY KEY, member_id TEXT NOT NULL, job_id TEXT, report_name TEXT NOT NULL,
                hospital_name TEXT, report_type TEXT, examination_date TEXT,
                page_count INTEGER NOT NULL DEFAULT 1, ocr_engine TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'reviewing', raw_text TEXT,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                FOREIGN KEY (member_id) REFERENCES family_member (id) ON DELETE CASCADE
             );
             CREATE TABLE report_candidate_item (
                id TEXT PRIMARY KEY, candidate_id TEXT NOT NULL, seq INTEGER NOT NULL,
                page_no INTEGER NOT NULL DEFAULT 1, raw_text TEXT, item_name TEXT NOT NULL,
                item_code TEXT, standard_item_id TEXT, result_text TEXT NOT NULL DEFAULT '',
                result_value REAL, unit TEXT, reference_min REAL, reference_max REAL,
                reference_text TEXT, abnormal_status TEXT NOT NULL DEFAULT 'unknown',
                confidence REAL NOT NULL DEFAULT 0, edited INTEGER NOT NULL DEFAULT 0,
                confirmed INTEGER NOT NULL DEFAULT 0, remark TEXT,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                FOREIGN KEY (candidate_id) REFERENCES report_candidate (id) ON DELETE CASCADE
             );
             INSERT INTO family_member VALUES ('m1','甲','unknown',NULL,NULL,NULL,NULL,NULL,NULL,1,1);
             INSERT INTO medical_report VALUES ('r1','m1','血常规',NULL,'检验报告',NULL,NULL,
                'completed','confirmed',NULL,NULL,1,1);
             INSERT INTO report_candidate VALUES
                ('c_done','m1',NULL,'血常规',NULL,'检验报告',NULL,1,'pdf','confirmed',NULL,1,1),
                ('c_wait','m1',NULL,'尿常规',NULL,'检验报告',NULL,1,'pdf','reviewing',NULL,1,1);
             INSERT INTO report_candidate_item VALUES
                ('i_done','c_done',1,1,NULL,'白细胞','',NULL,'6.0',6.0,'10^9/L',NULL,NULL,NULL,
                 'normal',1.0,0,1,NULL,1,1),
                ('i_wait','c_wait',1,1,NULL,'尿蛋白','',NULL,'阴性',NULL,NULL,NULL,NULL,NULL,
                 'normal',1.0,0,0,NULL,1,1);",
        )
        .unwrap();

        // 执行 v7：补 report_id 外键（无 job 表，回填为 NULL）。
        migrate(&conn).unwrap();

        // 手动模拟确认流程写入 report_id。
        conn.execute(
            "UPDATE report_candidate SET report_id = 'r1' WHERE id = 'c_done'",
            [],
        )
        .unwrap();

        // 删除报告：应级联删除已绑定报告的候选及其明细。
        conn.execute("DELETE FROM medical_report WHERE id = 'r1'", []).unwrap();

        let done: i64 = conn
            .query_row("SELECT COUNT(*) FROM report_candidate WHERE id='c_done'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(done, 0, "已绑定报告的候选必须被级联删除");
        let done_items: i64 = conn
            .query_row("SELECT COUNT(*) FROM report_candidate_item WHERE id='i_done'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(done_items, 0, "候选明细必须随候选一并删除");

        // 待复核候选（report_id 为 NULL）不得受影响。
        let wait: i64 = conn
            .query_row("SELECT COUNT(*) FROM report_candidate WHERE id='c_wait'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(wait, 1, "未绑定报告的待复核候选不得被误删");
    }

    /// v8 清理验收：只清孤儿/已确认无报告/已丢弃，待复核必须保留。
    #[test]
    fn v8_cleanup_removes_orphans_but_keeps_reviewing() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
             INSERT INTO schema_migrations VALUES (1,1),(2,1),(3,1),(4,1),(5,1),(6,1),(7,1);
             CREATE TABLE family_member (id TEXT PRIMARY KEY, name TEXT NOT NULL);
             CREATE TABLE medical_report (id TEXT PRIMARY KEY, member_id TEXT NOT NULL);
             CREATE TABLE report_candidate (
                id TEXT PRIMARY KEY, member_id TEXT NOT NULL, job_id TEXT, report_id TEXT,
                report_name TEXT NOT NULL, hospital_name TEXT, report_type TEXT,
                examination_date TEXT, page_count INTEGER NOT NULL DEFAULT 1,
                ocr_engine TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'reviewing',
                raw_text TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE report_candidate_item (
                id TEXT PRIMARY KEY, candidate_id TEXT NOT NULL, seq INTEGER NOT NULL
             );
             INSERT INTO family_member VALUES ('m1','甲');
             INSERT INTO medical_report VALUES ('r_live','m1');
             -- a: 待复核（必须保留）
             INSERT INTO report_candidate VALUES ('a','m1',NULL,NULL,'待复核',NULL,NULL,NULL,1,'pdf','reviewing',NULL,1,1);
             -- b: 已确认且报告存在（保留）
             INSERT INTO report_candidate VALUES ('b','m1',NULL,'r_live','已确认有报告',NULL,NULL,NULL,1,'pdf','confirmed',NULL,1,1);
             -- c: 已确认但 report_id 为 NULL（删除）
             INSERT INTO report_candidate VALUES ('c','m1',NULL,NULL,'已确认无报告',NULL,NULL,NULL,1,'pdf','confirmed',NULL,1,1);
             -- d: 已丢弃（删除）
             INSERT INTO report_candidate VALUES ('d','m1',NULL,NULL,'已丢弃',NULL,NULL,NULL,1,'pdf','discarded',NULL,1,1);
             INSERT INTO report_candidate_item VALUES ('i_a','a',1),('i_b','b',1),('i_c','c',1),('i_d','d',1);
             -- 孤儿明细（父不存在）
             INSERT INTO report_candidate_item VALUES ('i_orphan','ghost',1);",
        )
        .unwrap();

        migrate(&conn).unwrap();

        let remaining: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT id FROM report_candidate ORDER BY id")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.map(|r| r.unwrap()).collect()
        };
        assert_eq!(remaining, vec!["a", "b"], "只保留待复核与有效确认的候选");

        let items: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT id FROM report_candidate_item ORDER BY id")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.map(|r| r.unwrap()).collect()
        };
        assert_eq!(items, vec!["i_a", "i_b"], "明细随候选清理，孤儿明细被清除");
    }

    /// v9 验收：新列安装成功，历史报告按结果行所属分类多数票回填，无匹配保持 NULL。
    #[test]
    fn v9_backfills_report_category_from_results() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
             INSERT INTO schema_migrations SELECT 1,1 UNION ALL SELECT 2,1 UNION ALL SELECT 3,1
               UNION ALL SELECT 4,1 UNION ALL SELECT 5,1 UNION ALL SELECT 6,1
               UNION ALL SELECT 7,1 UNION ALL SELECT 8,1;
             CREATE TABLE examination_category (
                id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, parent_id TEXT,
                sort_order INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL
             );
             CREATE TABLE examination_item (
                id TEXT PRIMARY KEY, category_id TEXT NOT NULL, standard_name TEXT NOT NULL
             );
             CREATE TABLE examination_result (
                id TEXT PRIMARY KEY, report_id TEXT NOT NULL, item_id TEXT
             );
             CREATE TABLE medical_report (
                id TEXT PRIMARY KEY, member_id TEXT NOT NULL, report_name TEXT NOT NULL,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             INSERT INTO examination_category VALUES ('cat_cbc','血常规',NULL,10,1);
             INSERT INTO examination_category VALUES ('cat_liver','肝功能',NULL,20,1);
             INSERT INTO examination_item VALUES ('i_wbc','cat_cbc','白细胞');
             INSERT INTO examination_item VALUES ('i_rbc','cat_cbc','红细胞');
             INSERT INTO examination_item VALUES ('i_alt','cat_liver','谷丙转氨酶');
             INSERT INTO medical_report VALUES ('r_multi','m1','血常规',1,1);
             INSERT INTO medical_report VALUES ('r_empty','m1','纯文本报告',1,1);
             INSERT INTO medical_report VALUES ('r_unmatched','m1','未知项目',1,1);
             INSERT INTO examination_result VALUES ('e1','r_multi','i_wbc');
             INSERT INTO examination_result VALUES ('e2','r_multi','i_rbc');
             INSERT INTO examination_result VALUES ('e3','r_multi','i_alt');
             INSERT INTO examination_result VALUES ('e4','r_unmatched','item_ghost');",
        )
        .unwrap();

        let version = migrate(&conn).unwrap();
        assert_eq!(version, 12);
        assert!(column_exists(&conn, "medical_report", "category_id").unwrap());

        let value = |id: &str| -> Option<String> {
            conn.query_row(
                "SELECT category_id FROM medical_report WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(value("r_multi").as_deref(), Some("cat_cbc"), "多数票回填");
        assert_eq!(value("r_empty"), None, "无结果保持 NULL");
        assert_eq!(value("r_unmatched"), None, "无法匹配字典保持 NULL");
    }

    /// v10 验收：排序字段补齐，历史项目按分类内插入顺序回填 10/20/30。
    #[test]
    fn v10_adds_item_sort_order_and_backfills_by_category() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
             INSERT INTO schema_migrations SELECT 1,1 UNION ALL SELECT 2,1 UNION ALL SELECT 3,1
               UNION ALL SELECT 4,1 UNION ALL SELECT 5,1 UNION ALL SELECT 6,1
               UNION ALL SELECT 7,1 UNION ALL SELECT 8,1 UNION ALL SELECT 9,1;
             CREATE TABLE examination_item (
                id TEXT PRIMARY KEY, category_id TEXT NOT NULL, standard_name TEXT NOT NULL
             );
             INSERT INTO examination_item VALUES ('i_1','cat_1','项目一');
             INSERT INTO examination_item VALUES ('i_2','cat_1','项目二');
             INSERT INTO examination_item VALUES ('i_3','cat_2','项目三');",
        )
        .unwrap();

        let version = migrate(&conn).unwrap();
        assert_eq!(version, 12);
        assert!(column_exists(&conn, "examination_item", "sort_order").unwrap());

        let order = |id: &str| -> i64 {
            conn.query_row(
                "SELECT sort_order FROM examination_item WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(order("i_1"), 10);
        assert_eq!(order("i_2"), 20);
        assert_eq!(order("i_3"), 10);
    }
}
