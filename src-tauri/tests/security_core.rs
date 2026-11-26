//! 安全内核与核心业务逻辑的自动化验证。
//!
//! 覆盖：
//! 1. SQLCipher 实际生效（cipher_version 非空、文件非明文 SQLite）。
//! 2. 正确密码可解锁，错误密码被拒绝。
//! 3. 报告文件 AES-256-GCM 往返、篡改检测、错误密钥/错误 AAD 拒绝。
//! 4. 备份容器可生成、可校验、可暂存恢复。
//! 5. 报告文本解析与异常判定。

use health_trace_lib::database::{connection, migrations};
use health_trace_lib::security;
use health_trace_lib::services::{backup_service, export_service, file_service, parser};
use health_trace_lib::utils;
use std::path::PathBuf;

fn temp_root(tag: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("healthtrace-test-{tag}-{stamp}"));
    std::fs::create_dir_all(&dir).expect("创建临时目录失败");
    dir
}

fn keys(password: &str) -> (security::DerivedKeys, Vec<u8>) {
    let salt = security::new_salt();
    let keys = security::derive_keys(password, &salt).expect("密钥派生失败");
    (keys, salt)
}

#[test]
fn sqlcipher_is_compiled_in() {
    let version = connection::probe_cipher_version();
    assert!(
        version.is_some(),
        "PRAGMA cipher_version 为空，说明链接到了普通 SQLite"
    );
    let text = version.unwrap();
    println!("PRAGMA cipher_version = {text}");
    assert!(!text.trim().is_empty());
}

#[test]
fn database_is_encrypted_and_rejects_wrong_password() {
    let root = temp_root("db");
    let db_path = root.join("healthtrace.db");
    let (keys, salt) = keys("Health#2");

    {
        let conn = connection::open_encrypted(&db_path, &keys.db_key).expect("创建加密数据库失败");
        migrations::migrate(&conn).expect("执行迁移失败");
        conn.execute(
            "INSERT INTO family_member (id, name, gender, created_at, updated_at)
             VALUES ('m1', '张三', 'male', 1, 1)",
            [],
        )
        .expect("写入成员失败");
    }

    // 正确密钥可以再次打开并读到数据
    let conn = connection::open_encrypted(&db_path, &keys.db_key).expect("正确密钥应能解锁");
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM family_member", [], |row| row.get(0))
        .expect("读取成员数量失败");
    assert_eq!(count, 1);
    drop(conn);

    // 错误密码必须被拒绝，并映射为 WRONG_PASSWORD
    let wrong = security::derive_keys("Wrong#26", &salt).expect("派生失败");
    let err = connection::open_encrypted(&db_path, &wrong.db_key).expect_err("错误密码不应解锁");
    assert_eq!(err.code, "WRONG_PASSWORD", "错误密码应返回 WRONG_PASSWORD");

    // 文件头部不能是明文 SQLite 格式
    let head = std::fs::read(&db_path).expect("读取数据库文件失败");
    assert!(
        !head.starts_with(b"SQLite format 3\0"),
        "数据库文件仍是明文 SQLite 格式"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn report_file_encryption_roundtrip_and_tamper_detection() {
    let (keys, salt) = keys("Health#2");
    let plain = "%PDF-1.7 fake medical report content 血常规 白细胞".as_bytes().to_vec();

    let cipher = security::encrypt_blob(&keys.file_key, &plain, security::FILE_AAD).expect("加密失败");
    assert!(cipher.starts_with(security::FILE_MAGIC));
    assert!(
        !cipher.windows(plain.len().min(8)).any(|w| w == &plain[..plain.len().min(8)]),
        "密文中不应出现明文片段"
    );

    let out = security::decrypt_blob(&keys.file_key, &cipher, security::FILE_AAD).expect("解密失败");
    assert_eq!(out, plain, "解密结果应与原文一致");

    // 篡改密文 → 认证失败
    let mut tampered = cipher.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    assert!(
        security::decrypt_blob(&keys.file_key, &tampered, security::FILE_AAD).is_err(),
        "篡改后的密文必须解密失败"
    );

    // 错误密钥 → 失败
    let other = security::derive_keys("Other#26", &salt).expect("派生失败");
    assert!(
        security::decrypt_blob(&other.file_key, &cipher, security::FILE_AAD).is_err(),
        "错误密钥必须解密失败"
    );

    // 错误 AAD（跨用途替换）→ 失败
    assert!(
        security::decrypt_blob(&keys.file_key, &cipher, b"another-purpose").is_err(),
        "AAD 不匹配时必须解密失败"
    );
}

#[test]
fn export_plain_copy_restores_readable_database() {
    let root = temp_root("export");
    let data_dir = root.join("data");
    std::fs::create_dir_all(&data_dir).expect("创建数据目录失败");
    let db_path = data_dir.join("healthtrace.db");
    let meta_path = data_dir.join("meta.json");
    let (keys, salt) = keys("Health#2");

    {
        let conn = connection::open_encrypted(&db_path, &keys.db_key).expect("创建数据库失败");
        migrations::migrate(&conn).expect("迁移失败");
        conn.execute(
            "INSERT INTO family_member (id, name, gender, created_at, updated_at)
             VALUES ('m1', '王五', 'male', 1, 1)",
            [],
        )
        .expect("写入成员失败");
    }

    let meta = serde_json::json!({
        "app": "healthtrace",
        "formatVersion": 1,
        "kdf": "argon2id",
        "kdfParams": {
            "mCost": security::KDF_M_COST,
            "tCost": security::KDF_T_COST,
            "pCost": security::KDF_P_COST,
            "outputLen": security::KDF_OUTPUT_LEN,
        },
        "salt": utils::base64_encode(&salt),
        "createdAt": 1,
    });
    std::fs::write(&meta_path, meta.to_string()).expect("写入 meta.json 失败");

    let out = root.join("plain.db");
    let objects = export_service::export_plain_copy(&data_dir, "Health#2", &out)
        .expect("导出明文副本失败");
    assert!(objects > 0, "应导出到数据库对象");
    assert!(out.exists(), "明文副本应存在");

    // 明文副本应能被普通 SQLite 打开并读到业务数据。
    let plain = rusqlite::Connection::open(&out).expect("明文副本应能被普通 SQLite 打开");
    let name: String = plain
        .query_row("SELECT name FROM family_member WHERE id = 'm1'", [], |r| r.get(0))
        .expect("读取明文数据失败");
    assert_eq!(name, "王五");
    drop(plain);

    // 错误密码必须失败。
    let wrong_out = root.join("wrong.db");
    assert!(
        export_service::export_plain_copy(&data_dir, "Wrong#26", &wrong_out).is_err(),
        "错误密码不应导出成功"
    );
    assert!(!wrong_out.exists(), "失败时不应留下明文文件");

    // 禁止把明文副本写进数据目录。
    assert!(
        export_service::export_plain_copy(&data_dir, "Health#2", &data_dir.join("plain.db")).is_err(),
        "不应允许明文副本写入数据目录"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn master_key_derivation_is_deterministic_and_salt_bound() {
    let salt = security::new_salt();
    let a = security::derive_keys("Health#2", &salt).expect("派生失败");
    let b = security::derive_keys("Health#2", &salt).expect("派生失败");
    assert_eq!(*a.db_key, *b.db_key, "相同密码与盐必须得到相同密钥");
    assert_ne!(*a.db_key, *a.file_key, "数据库密钥与文件密钥必须不同");

    let other_salt = security::new_salt();
    let c = security::derive_keys("Health#2", &other_salt).expect("派生失败");
    assert_ne!(*a.db_key, *c.db_key, "不同盐必须得到不同密钥");
}

#[test]
fn password_policy_rejects_weak_passwords() {
    assert!(security::validate_password_strength("12345678").is_err(), "纯数字应被拒绝");
    assert!(security::validate_password_strength("abc").is_err(), "不足 8 位应被拒绝");
    assert!(security::validate_password_strength("Health#2").is_ok(), "8 位合规密码应通过");

    let too_long = security::validate_password_strength("Health#2026")
        .expect_err("超过 8 位应被拒绝");
    assert_eq!(too_long.code, "VALIDATION_ERROR");
    assert!(too_long.message.contains("8 位"));

    let too_short = security::validate_password_strength("Hea#2")
        .expect_err("不足 8 位应被拒绝");
    assert!(too_short.message.contains("8 位"));
}

#[test]
fn backup_container_roundtrip() {
    let root = temp_root("backup");
    let data_dir = root.join("data");
    let vault = data_dir.join("vault");
    std::fs::create_dir_all(&vault).expect("创建目录失败");
    let db_path = data_dir.join("healthtrace.db");
    let (keys, _salt) = keys("Health#2");

    let conn = connection::open_encrypted(&db_path, &keys.db_key).expect("创建数据库失败");
    migrations::migrate(&conn).expect("迁移失败");
    conn.execute(
        "INSERT INTO family_member (id, name, gender, created_at, updated_at)
         VALUES ('m1', '李四', 'female', 1, 1)",
        [],
    )
    .expect("写入成员失败");

    let (rel_name, _hash) =
        file_service::store_encrypted(&vault, &keys.file_key, b"fake-pdf-bytes").expect("加密文件失败");

    let backups = root.join("backups");
    let output = backup_service::create_backup(
        &conn,
        &data_dir,
        &vault,
        &keys.file_key,
        &backups,
        true,
        "test",
        1,
    )
    .expect("创建备份失败");

    assert!(output.path.exists(), "备份文件应存在");
    assert_eq!(output.manifest.file_count, 1, "备份应包含 1 个报告文件");
    assert!(output.size > 0);

    // 校验：结构与数据库可读性
    let (manifest, readable) =
        backup_service::verify_backup(&output.path, &keys.file_key, &keys.db_key, &root.join("staging"))
            .expect("校验备份失败");
    assert!(readable, "备份中的数据库应能用当前密钥打开");
    assert_eq!(manifest.app_version, "test");

    // 暂存恢复：数据库与报告密文都应被展开
    let staged =
        backup_service::stage_restore(&output.path, &keys.file_key, &root.join("staging-restore"))
            .expect("暂存恢复失败");
    assert!(staged.db_path.exists(), "恢复出的数据库文件应存在");
    assert!(
        staged.vault_dir.join(&rel_name).exists(),
        "恢复出的报告密文应存在"
    );
    backup_service::cleanup_staging(&staged.staging_dir);

    // 用错误主密码派生出的密钥必须无法解密备份
    let wrong = security::derive_keys("Wrong#26", &security::new_salt()).expect("派生失败");
    assert!(
        backup_service::verify_backup(&output.path, &wrong.file_key, &wrong.db_key, &root.join("staging2")).is_err(),
        "错误密钥不应能校验通过"
    );

    drop(conn);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn change_password_rekeys_database_and_vault() {
    use health_trace_lib::commands::auth;
    use health_trace_lib::state::AppState;

    let root = temp_root("change-password");
    let state = AppState::new(root.clone());
    auth::initialize(&state, "Health#2").expect("初始化失败");

    let old_file_key = state.file_key().expect("读取旧文件密钥失败");
    let old_salt = state.read_meta().expect("读取 meta 失败").salt;
    let plain = b"fake report bytes for password change";
    let (rel_name, _) = file_service::store_encrypted(&state.vault_dir(), &old_file_key, plain)
        .expect("写入加密报告失败");

    // 当前密码错误：必须拒绝且不改动任何状态
    let err = auth::change_workspace_password(
        &state,
        auth::PasswordChangeInput {
            current_password: "Wrong#26".to_string(),
            new_password: "New#2026".to_string(),
        },
    )
    .expect_err("错误当前密码应被拒绝");
    assert_eq!(err.code, "WRONG_PASSWORD");
    assert_eq!(state.read_meta().unwrap().salt, old_salt);

    // 新密码不符合规则：必须拒绝
    let err = auth::change_workspace_password(
        &state,
        auth::PasswordChangeInput {
            current_password: "Health#2".to_string(),
            new_password: "Short#1".to_string(),
        },
    )
    .expect_err("不合规新密码应被拒绝");
    assert_eq!(err.code, "VALIDATION_ERROR");

    // 正常修改
    let outcome = auth::change_workspace_password(
        &state,
        auth::PasswordChangeInput {
            current_password: "Health#2".to_string(),
            new_password: "New#2026".to_string(),
        },
    )
    .expect("修改密码失败");
    assert_eq!(outcome.file_count, 1);
    assert!(state.is_unlocked(), "修改后当前会话应保持解锁");
    assert_ne!(state.read_meta().unwrap().salt, old_salt, "盐必须更新");

    // 报告密文已换新密钥：旧密钥无法解密，新密钥可解密
    let cipher = std::fs::read(state.vault_dir().join(&rel_name)).expect("读取报告密文失败");
    assert!(
        security::decrypt_blob(&old_file_key, &cipher, security::FILE_AAD).is_err(),
        "旧文件密钥不应再解密报告"
    );
    let new_file_key = state.file_key().expect("读取新文件密钥失败");
    assert_eq!(
        security::decrypt_blob(&new_file_key, &cipher, security::FILE_AAD).expect("新密钥解密失败"),
        plain
    );

    // 数据库已换密钥：旧密码不能解锁，新密码可以
    state.lock();
    assert!(auth::unlock_workspace(&state, "Health#2").is_err());
    auth::unlock_workspace(&state, "New#2026").expect("新密码应能解锁");

    state.lock();
    let _ = std::fs::remove_dir_all(&root);
}

/// 规则变更兼容性：旧库用 12 位密码创建，新版本解锁入口不得因长度拒绝。
#[test]
fn legacy_long_password_can_unlock() {
    use health_trace_lib::commands::auth;
    use health_trace_lib::state::{AppState, KdfParams, MetaFile};

    let root = temp_root("legacy-password");
    let state = AppState::new(root.clone());
    state.ensure_layout().expect("创建工作区失败");

    let old_password = "OldLong#2026";
    let salt = security::new_salt();
    let keys = security::derive_keys(old_password, &salt).expect("派生失败");
    {
        let conn = connection::open_encrypted(&state.db_path(), &keys.db_key).expect("创建旧库失败");
        migrations::migrate(&conn).expect("迁移失败");
    }
    state
        .write_meta(&MetaFile {
            app: "healthtrace".to_string(),
            format_version: 1,
            kdf: "argon2id".to_string(),
            kdf_params: KdfParams {
                m_cost: security::KDF_M_COST,
                t_cost: security::KDF_T_COST,
                p_cost: security::KDF_P_COST,
                output_len: security::KDF_OUTPUT_LEN,
            },
            salt: utils::base64_encode(&salt),
            created_at: utils::now_ms(),
        })
        .expect("写入 meta 失败");

    assert!(state.initialized());
    auth::unlock_workspace(&state, old_password).expect("旧 12 位密码必须能解锁");
    assert!(state.is_unlocked());

    state.lock();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn delete_import_job_removes_unconfirmed_candidate() {
    use health_trace_lib::commands::auth;
    use health_trace_lib::database::repository::candidate as cand_repo;
    use health_trace_lib::state::AppState;

    let root = temp_root("delete-job");
    let state = AppState::new(root.clone());
    auth::initialize(&state, "Health#2").expect("初始化失败");

    state
        .with_db(|conn| {
            let now = utils::now_ms();
            conn.execute(
                "INSERT INTO family_member (id, name, gender, created_at, updated_at)
                 VALUES ('m1', '张三', 'male', ?1, ?1)",
                [now],
            )?;
            conn.execute(
                "INSERT INTO report_import_job
                 (id, member_id, source_filename, file_type, status, progress, engine,
                  candidate_id, encrypted_path, created_at, updated_at)
                 VALUES ('job-1', 'm1', 'a.pdf', 'pdf', 'needs_review', 100, 'test',
                         'cand-1', 'vault/a.bin', ?1, ?1)",
                [now],
            )?;
            conn.execute(
                "INSERT INTO report_candidate
                 (id, member_id, job_id, report_name, ocr_engine, status, created_at, updated_at)
                 VALUES ('cand-1', 'm1', 'job-1', '测试报告', 'test', 'reviewing', ?1, ?1)",
                [now],
            )?;
            conn.execute(
                "INSERT INTO report_candidate_item
                 (id, candidate_id, seq, item_name, result_text, created_at, updated_at)
                 VALUES ('item-1', 'cand-1', 1, '白细胞', '7.0', ?1, ?1)",
                [now],
            )?;

            let path = cand_repo::delete_job(conn, "job-1")?;
            assert_eq!(path.as_deref(), Some("vault/a.bin"));

            let jobs: i64 = conn.query_row("SELECT COUNT(*) FROM report_import_job", [], |r| r.get(0))?;
            let candidates: i64 = conn.query_row("SELECT COUNT(*) FROM report_candidate", [], |r| r.get(0))?;
            let items: i64 = conn.query_row("SELECT COUNT(*) FROM report_candidate_item", [], |r| r.get(0))?;
            assert_eq!((jobs, candidates, items), (0, 0, 0));
            Ok(())
        })
        .expect("删除导入记录失败");

    state.lock();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn parser_extracts_lab_items_and_abnormal_status() {
    let text = "\
XX市第一人民医院 检验报告单
血常规检验报告
姓名：张三    性别：男    检查日期：2026-01-15
白细胞计数 WBC 6.2 10^9/L 3.5-9.5
谷丙转氨酶(ALT) 56 U/L 9-50
血红蛋白 HGB 128 g/L 130-175
联系电话：13800000000
";
    let dict = vec![
        "白细胞计数".to_string(),
        "谷丙转氨酶".to_string(),
        "血红蛋白".to_string(),
    ];
    let parsed = parser::parse_report(text, 1, &dict);

    assert!(parsed.hospital.is_some(), "应识别出医院名称");
    assert_eq!(parsed.exam_date.as_deref(), Some("2026-01-15 00:00:00"));
    assert_eq!(parsed.report_type.as_deref(), Some("血常规"));

    let alt = parsed
        .items
        .iter()
        .find(|i| i.name.contains("谷丙转氨酶"))
        .expect("应解析出谷丙转氨酶");
    assert_eq!(alt.result_text, "56");
    assert_eq!(alt.unit.as_deref(), Some("U/L"));
    assert_eq!(alt.ref_min, Some(9.0));
    assert_eq!(alt.ref_max, Some(50.0));
    assert_eq!(alt.code.as_deref(), Some("ALT"));

    assert_eq!(
        utils::classify_abnormal(Some(56.0), Some(9.0), Some(50.0), "56"),
        "high",
        "超出上限应判定为偏高"
    );
    assert_eq!(
        utils::classify_abnormal(Some(128.0), Some(130.0), Some(175.0), "128"),
        "low"
    );
    assert_eq!(
        utils::classify_abnormal(Some(6.2), Some(3.5), Some(9.5), "6.2"),
        "normal"
    );
    assert_eq!(utils::classify_abnormal(None, None, None, "阴性"), "normal");
    assert_eq!(utils::classify_abnormal(None, None, None, "阳性"), "abnormal");
    assert_eq!(utils::classify_abnormal(Some(1.0), None, None, "1"), "unknown");

    // 页眉里的电话号码不应被当成检测项目
    assert!(
        !parsed.items.iter().any(|i| i.name.contains("电话")),
        "页眉字段不应成为检测项目"
    );
}

#[test]
fn vault_path_traversal_is_blocked() {
    let root = temp_root("vault");
    let vault = root.join("vault");
    std::fs::create_dir_all(&vault).expect("创建 vault 失败");

    assert!(file_service::resolve_in_vault(&vault, "../secret.bin").is_err());
    assert!(file_service::resolve_in_vault(&vault, "sub/dir.bin").is_err());
    assert!(file_service::resolve_in_vault(&vault, "C:\\Windows\\system32\\config.bin").is_err());
    assert!(file_service::resolve_in_vault(&vault, "note.txt").is_err());

    let ok = format!("{}.bin", "0123456789abcdef");
    assert!(file_service::resolve_in_vault(&vault, &ok).is_ok());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn workspace_initialize_lock_and_unlock_flow() {
    use health_trace_lib::commands::auth;
    use health_trace_lib::state::AppState;

    let root = temp_root("workspace");
    let state = AppState::new(root.clone());

    // 未初始化时解锁必须失败
    let err = auth::unlock_workspace(&state, "Health#2").expect_err("未初始化不应解锁");
    assert_eq!(err.code, "DB_NOT_INITIALIZED");

    // 弱密码拒绝
    assert!(auth::initialize(&state, "12345678").is_err());

    // 正常初始化
    auth::initialize(&state, "Health#2").expect("初始化失败");
    assert!(state.initialized(), "初始化后应存在 meta.json 与数据库");
    assert!(state.is_unlocked(), "初始化完成后应处于解锁状态");

    // meta.json 不得包含主密码
    let meta_text = std::fs::read_to_string(state.meta_path()).expect("读取 meta.json 失败");
    assert!(!meta_text.contains("Health#2"), "meta.json 不得出现主密码");
    assert!(meta_text.contains("argon2id"), "meta.json 应记录 KDF 类型");

    // 锁定后连接与密钥都应释放
    state.lock();
    assert!(!state.is_unlocked(), "锁定后应为未解锁状态");
    let err = state
        .with_db(|_| Ok(()))
        .expect_err("锁定后不允许访问数据库");
    assert_eq!(err.code, "DB_LOCKED");

    // 兼容旧库：解锁入口不校验长度，长密码走真实的解密校验而非长度校验
    let err = auth::unlock_workspace(&state, "Health#2026")
        .expect_err("长密码与当前密钥不符，应返回密码错误而非长度错误");
    assert_eq!(err.code, "WRONG_PASSWORD");

    // 错误密码拒绝
    let err = auth::unlock_workspace(&state, "Wrong#26").expect_err("错误密码不应解锁");
    assert_eq!(err.code, "WRONG_PASSWORD");

    // 正确密码解锁
    auth::unlock_workspace(&state, "Health#2").expect("正确密码应解锁");
    assert!(state.is_unlocked());

    // 重复初始化应被拒绝
    let err = auth::initialize(&state, "Health#2").expect_err("重复初始化应被拒绝");
    assert_eq!(err.code, "ALREADY_INITIALIZED");

    // 默认字典已写入（公共参考数据）
    let items: i64 = state
        .with_db(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM examination_item", [], |r| r.get(0))?))
        .expect("读取字典失败");
    assert!(items >= 40, "字典项目数量异常：{items}");

    state.lock();
    let _ = std::fs::remove_dir_all(&root);
}

/// 真实血常规报告：代号在前、单位并入参考范围、#/% 缩写、↑/↓ 提示。
#[test]
fn parser_handles_real_blood_report() {
    let text = "\
河南省人民医院检验报告单
血常规
样本号：11 仪器：血球仪XN9100
WBC 白细胞 7.70 3.5—9.5 10^9/L
#NEUT 中性粒细胞计数 5.79 1.8—6.3 10^9/L
%NEUT 中性粒细胞百分比 75.3 40—75 % ↑
#LYMPH 淋巴细胞计数 1.32 1.1—3.2 10^9/L
%LYMPH 淋巴细胞百分比 17.1 20—50 % ↓
#MONO 单核细胞计数 0.51 0.1—0.6 10^9/L
%MONO 单核细胞百分比 6.6 3—10 %
#EOS 嗜酸性粒细胞计数 0.07 0.02—0.52 10^9/L
%EOS 嗜酸性粒细胞百分比 0.9 0.4—8 %
#BASO 嗜碱性粒细胞计数 0.01 0—0.06 10^9/L
%BASO 嗜碱性粒细胞百分比 0.1 0—1 %
RBC 红细胞 4.06 4.3—5.8 10^12/L ↓
HGB 血红蛋白 122.0 130—175 g/L ↓
HCT 红细胞压积 37.80 40—50 % ↓
MCV 红细胞平均体积 93.1 82—100 fL
MCH 平均血红蛋白量 30.0 27—34 pg
MCHC 平均血红蛋白浓度 323 316—354 g/L
RDW-SD 红细胞分布宽度SD 46 35—56 fL
RDW-CV 红细胞分布宽度CV 13.5 10—15 %
PLT 血小板 106 125—350 10^9/L ↓
NRBC# 有核红细胞计数 0 10^9/L NRBC% 有核红细胞比率 0 /100WBC
标本采样时间：2024/02/06 07:35
";
    let parsed = parser::parse_report(text, 1, &[]);
    assert_eq!(parsed.report_type.as_deref(), Some("血常规"));
    assert_eq!(parsed.exam_date.as_deref(), Some("2024-02-06 07:35:00"));
    assert_eq!(parsed.items.len(), 22, "应完整解析出报告中的 22 项，实际 {}", parsed.items.len());

    let wbc = parsed.items.iter().find(|i| i.code.as_deref() == Some("WBC")).expect("WBC");
    assert_eq!(wbc.name, "白细胞");
    assert_eq!(wbc.result_text, "7.70");
    assert_eq!(wbc.unit.as_deref(), Some("10^9/L"));
    assert_eq!(wbc.ref_min, Some(3.5));
    assert_eq!(wbc.ref_max, Some(9.5));

    let neut_pct = parsed.items.iter().find(|i| i.code.as_deref() == Some("%NEUT")).expect("%NEUT");
    assert_eq!(neut_pct.name, "中性粒细胞百分比");
    assert_eq!(neut_pct.result_text, "75.3");
    assert_eq!(neut_pct.unit.as_deref(), Some("%"));
    assert_eq!(neut_pct.ref_min, Some(40.0));
    assert_eq!(neut_pct.ref_max, Some(75.0));
    assert_eq!(neut_pct.abnormal_status, "high");
    assert_eq!(utils::classify_abnormal(Some(75.3), Some(40.0), Some(75.0), "75.3"), "high");

    let nrbc = parsed.items.iter().find(|i| i.code.as_deref() == Some("NRBC#")).expect("NRBC#");
    assert_eq!(nrbc.result_text, "0");

    let rbc = parsed.items.iter().find(|i| i.code.as_deref() == Some("RBC")).expect("RBC");
    assert_eq!(rbc.result_text, "4.06");
    assert_eq!(rbc.abnormal_status, "low");
    assert_eq!(utils::classify_abnormal(Some(4.06), Some(4.3), Some(5.8), "4.06"), "low");

    // 页眉字段不应成为检测项目
    assert!(parsed.items.iter().all(|i| !i.name.contains("仪器") && !i.name.contains("采样")));
}

/// 真实尿常规报告：定性结果（-/黄色/清亮）、-/± 参考范围、X'TAL/Cond. 特殊缩写、/ul /HPF mS/cm 单位。
#[test]
fn parser_handles_real_urine_report() {
    let text = "\
河南省人民医院检验报告单
尿常规
样本号：13 仪器：尿常规UN3000
COL 颜色 黄色 —
TRA 透明度 清亮 —
SG 比重 1.016 1.003—1.03
PH 酸碱度 5.5 4.5—8
PRO 蛋白质 - -
LEU 白细胞酯酶 - -
BLD 隐血 - -
GLU 尿糖 - -
URO 尿胆原 - -/±
BIL 胆红素 - -
NIT 亚硝酸盐 - -
KET 酮体 - -
WBC 白细胞计数 1.2 0—28 /ul WBC-M 白细胞(高倍视野) 0.22 0—5 /HPF
RBC 红细胞计数 1.5 0—25 /ul
RBC-M 红细胞(高倍视野) 0.27 0—3 /HPF
EC 上皮细胞计数 0.70 0—10 /ul
EC-M 上皮细胞(高倍视野) 0.13 0—5 /HPF
CAST 管型计数 0.00 0—2 /ul
BACT 细菌计数 11.5 0—400 /ul
SRC 小圆上皮细胞 0.4 -
YLC 类酵母细胞 0.0 0—5 /ul
X'TAL 结晶 0.0 0—10 /ul
MUCUS 粘液丝 0.00 -
Cond. 电导率 11.4 5—38 mS/cm
标本采样时间：2024/02/05 09:27:35
";
    let parsed = parser::parse_report(text, 1, &[]);
    assert_eq!(parsed.report_type.as_deref(), Some("尿常规"));
    assert_eq!(parsed.exam_date.as_deref(), Some("2024-02-05 09:27:35"));
    assert_eq!(parsed.items.len(), 25, "应完整解析出报告中的 25 项，实际 {}", parsed.items.len());

    let col = parsed.items.iter().find(|i| i.code.as_deref() == Some("COL")).expect("COL");
    assert_eq!(col.name, "颜色");
    assert_eq!(col.result_text, "黄色");

    let pro = parsed.items.iter().find(|i| i.code.as_deref() == Some("PRO")).expect("PRO");
    assert_eq!(pro.result_text, "-");
    assert_eq!(utils::classify_abnormal(None, None, None, "-"), "normal");

    let sg = parsed.items.iter().find(|i| i.code.as_deref() == Some("SG")).expect("SG");
    assert_eq!(sg.result_text, "1.016");
    assert_eq!(sg.ref_min, Some(1.003));
    assert_eq!(sg.ref_max, Some(1.03));

    let xt_al = parsed.items.iter().find(|i| i.code.as_deref() == Some("X'TAL")).expect("X'TAL");
    assert_eq!(xt_al.name, "结晶");
    assert_eq!(xt_al.result_text, "0.0");
    assert_eq!(xt_al.unit.as_deref(), Some("/ul"));

    let cond = parsed.items.iter().find(|i| i.code.as_deref() == Some("Cond.")).expect("Cond.");
    assert_eq!(cond.name, "电导率");
    assert_eq!(cond.unit.as_deref(), Some("mS/cm"));

    let wbc = parsed.items.iter().find(|i| i.code.as_deref() == Some("WBC")).expect("尿 WBC");
    assert_eq!(wbc.name, "白细胞计数");
    assert_eq!(wbc.result_text, "1.2");
    assert_eq!(wbc.unit.as_deref(), Some("/ul"));
}

/// Windows OCR 中文逐字加空格 + 左右双栏合并行的回归用例。
#[test]
fn parser_handles_ocr_spaced_chinese_and_two_columns() {
    let text = "WBC 白 细 胞 7.70 3.5—9.5 10^9/L MCV 红 细 胞 平 均 体 积 93.1 82—100 fL";
    let parsed = parser::parse_report(text, 1, &[]);
    assert_eq!(parsed.items.len(), 2, "应拆出左右两栏两条记录");

    let wbc = parsed.items.iter().find(|i| i.code.as_deref() == Some("WBC")).expect("WBC");
    assert_eq!(wbc.name, "白细胞");
    assert_eq!(wbc.result_text, "7.70");
    assert_eq!(wbc.unit.as_deref(), Some("10^9/L"));

    let mcv = parsed.items.iter().find(|i| i.code.as_deref() == Some("MCV")).expect("MCV");
    assert_eq!(mcv.name, "红细胞平均体积");
    assert_eq!(mcv.result_text, "93.1");
}

/// v2 字典种子 + 同代号跨类型（血/尿 WBC、RBC）按报告类型正确消歧。
#[test]
fn dictionary_v2_and_category_disambiguation() {
    use health_trace_lib::commands::auth;
    use health_trace_lib::database::repository::dictionary;
    use health_trace_lib::state::AppState;

    let root = temp_root("dict-v2");
    let state = AppState::new(root.clone());
    auth::initialize(&state, "Health#2").expect("初始化失败");

    state
        .with_db(|conn| {
            // v2 新增项存在
            assert!(dictionary::match_item(conn, "中性粒细胞计数", Some("#NEUT"), Some("cat_cbc"))?.is_some());
            assert!(dictionary::match_item(conn, "尿隐血", Some("BLD"), Some("cat_urine"))?.is_some());

            // WBC：血常规 → 白细胞；尿常规 → 尿白细胞计数
            let blood_wbc = dictionary::match_item(conn, "白细胞", Some("WBC"), Some("cat_cbc"))?;
            assert_eq!(blood_wbc.as_deref(), Some("item_WBC"));
            let urine_wbc = dictionary::match_item(conn, "白细胞计数", Some("WBC"), Some("cat_urine"))?;
            assert_eq!(urine_wbc.as_deref(), Some("item_U_WBC"));

            // RBC：血常规 → 红细胞计数；尿常规 → 尿红细胞计数
            let blood_rbc = dictionary::match_item(conn, "红细胞", Some("RBC"), Some("cat_cbc"))?;
            assert_eq!(blood_rbc.as_deref(), Some("item_RBC"));
            let urine_rbc = dictionary::match_item(conn, "红细胞计数", Some("RBC"), Some("cat_urine"))?;
            assert_eq!(urine_rbc.as_deref(), Some("item_U_RBC"));

            // %NEUT 别名兼容（v2 已为 item_NEUT 追加 %NEUT）
            let neut_pct = dictionary::match_item(conn, "中性粒细胞百分比", Some("%NEUT"), Some("cat_cbc"))?;
            assert_eq!(neut_pct.as_deref(), Some("item_NEUT"));
            Ok(())
        })
        .expect("字典校验失败");

    state.lock();
    let _ = std::fs::remove_dir_all(&root);
}
