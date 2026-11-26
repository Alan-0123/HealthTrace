//! 数据库迁移：以版本号递增，迁移记录写入 `schema_migrations`。
//!
//! 严禁在迁移中改动医疗结果数据；仅允许建表、建索引、写入公共字典（检测项目分类/项目）
//! 以及对枚举字段做口径归一化（如报告类型收敛为三类）。

use crate::errors::{AppError, AppResult};
use crate::utils;
use rusqlite::Connection;

/// 当前代码期望的数据库结构版本。
pub const SCHEMA_VERSION: i64 = 3;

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

    if current > SCHEMA_VERSION {
        return Err(AppError::internal(format!(
            "数据库结构版本（{current}）高于当前程序支持的版本（{SCHEMA_VERSION}），请升级程序。"
        )));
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
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

-- 检测项目字典（aliases 为逗号分隔的同义词）
CREATE TABLE examination_item (
    id           TEXT PRIMARY KEY,
    category_id  TEXT NOT NULL,
    standard_name TEXT NOT NULL,
    english_name TEXT,
    abbreviation TEXT,
    aliases      TEXT,
    default_unit TEXT,
    result_type  TEXT NOT NULL DEFAULT 'numeric',
    description  TEXT,
    created_at   INTEGER NOT NULL,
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
