//! 家庭成员仓储层。所有查询都以 `family_member.id` 为隔离边界。

use crate::errors::{AppError, AppResult};
use crate::models::FamilyMember;
use crate::utils;
use rusqlite::{params, Connection, OptionalExtension, Row};

const MEMBER_SELECT: &str = "
SELECT m.id, m.name, m.gender, m.birthday, m.height, m.weight, m.blood_type,
       m.avatar_file_id, m.remark, m.created_at, m.updated_at,
       (SELECT COUNT(*) FROM medical_report r WHERE r.member_id = m.id),
       (SELECT COUNT(*) FROM examination_result e
          WHERE e.member_id = m.id AND e.abnormal_status IN ('high','low','abnormal')),
       (SELECT MAX(r.examination_date) FROM medical_report r WHERE r.member_id = m.id)
FROM family_member m";

fn map_member(row: &Row<'_>) -> rusqlite::Result<FamilyMember> {
    Ok(FamilyMember {
        id: row.get(0)?,
        name: row.get(1)?,
        gender: row.get(2)?,
        birthday: row.get(3)?,
        height: row.get(4)?,
        weight: row.get(5)?,
        blood_type: row.get(6)?,
        avatar_file_id: row.get(7)?,
        remark: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        report_count: row.get(11)?,
        abnormal_count: row.get(12)?,
        last_exam_date: row.get(13)?,
    })
}

pub fn list(conn: &Connection) -> AppResult<Vec<FamilyMember>> {
    let sql = format!("{MEMBER_SELECT} ORDER BY m.created_at ASC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], map_member)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<FamilyMember>> {
    let sql = format!("{MEMBER_SELECT} WHERE m.id = ?1");
    let mut stmt = conn.prepare(&sql)?;
    Ok(stmt.query_row([id], map_member).optional()?)
}

pub fn get_or_err(conn: &Connection, id: &str) -> AppResult<FamilyMember> {
    get(conn, id)?.ok_or_else(|| AppError::not_found("家庭成员不存在或已被删除。"))
}

fn normalize_gender(value: Option<&str>) -> AppResult<String> {
    match value.unwrap_or("unknown").trim() {
        "male" | "男" => Ok("male".into()),
        "female" | "女" => Ok("female".into()),
        "" | "unknown" => Ok("unknown".into()),
        other => Err(AppError::validation(format!("性别取值不合法：{other}"))),
    }
}

fn normalize_measure(value: Option<f64>, label: &str, max: f64) -> AppResult<Option<f64>> {
    match value {
        None => Ok(None),
        Some(v) => {
            if !v.is_finite() || v <= 0.0 || v > max {
                return Err(AppError::validation(format!(
                    "{label} 需为 0 到 {max} 之间的数值。"
                )));
            }
            Ok(Some((v * 10.0).round() / 10.0))
        }
    }
}

pub fn create(conn: &Connection, input: &crate::models::MemberInput) -> AppResult<FamilyMember> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::validation("成员姓名不能为空。"));
    }
    if name.chars().count() > 30 {
        return Err(AppError::validation("成员姓名长度不能超过 30 个字符。"));
    }
    let gender = normalize_gender(input.gender.as_deref())?;
    let birthday = utils::clean_opt(input.birthday.clone());
    if let Some(b) = &birthday {
        if !utils::is_valid_date(b) {
            return Err(AppError::validation("出生日期格式应为 YYYY-MM-DD。"));
        }
        if b.as_str() > utils::today().as_str() {
            return Err(AppError::validation("出生日期不能晚于今天。"));
        }
    }
    let height = normalize_measure(input.height, "身高（cm）", 300.0)?;
    let weight = normalize_measure(input.weight, "体重（kg）", 500.0)?;
    let id = utils::new_id();
    let now = utils::now_ms();
    conn.execute(
        "INSERT INTO family_member
         (id, name, gender, birthday, height, weight, blood_type, avatar_file_id, remark, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, ?9)",
        params![
            id,
            name,
            gender,
            birthday,
            height,
            weight,
            utils::clean_opt(input.blood_type.clone()),
            utils::clean_opt(input.remark.clone()),
            now
        ],
    )?;
    get_or_err(conn, &id)
}

pub fn update(
    conn: &Connection,
    id: &str,
    input: &crate::models::MemberInput,
) -> AppResult<FamilyMember> {
    let existing = get_or_err(conn, id)?;
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::validation("成员姓名不能为空。"));
    }
    if name.chars().count() > 30 {
        return Err(AppError::validation("成员姓名长度不能超过 30 个字符。"));
    }
    let gender = normalize_gender(input.gender.as_deref())?;
    let birthday = utils::clean_opt(input.birthday.clone());
    if let Some(b) = &birthday {
        if !utils::is_valid_date(b) {
            return Err(AppError::validation("出生日期格式应为 YYYY-MM-DD。"));
        }
    }
    let height = normalize_measure(input.height, "身高（cm）", 300.0)?;
    let weight = normalize_measure(input.weight, "体重（kg）", 500.0)?;
    conn.execute(
        "UPDATE family_member SET name = ?1, gender = ?2, birthday = ?3, height = ?4,
                weight = ?5, blood_type = ?6, remark = ?7, updated_at = ?8
         WHERE id = ?9",
        params![
            name,
            gender,
            birthday,
            height,
            weight,
            utils::clean_opt(input.blood_type.clone()),
            utils::clean_opt(input.remark.clone()),
            utils::now_ms(),
            id
        ],
    )?;
    let _ = existing;
    get_or_err(conn, id)
}

pub fn report_count(conn: &Connection, member_id: &str) -> AppResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM medical_report WHERE member_id = ?1",
        [member_id],
        |row| row.get(0),
    )?)
}

/// 删除成员。调用方必须先确认报告的处置方式（级联删除或拒绝）。
pub fn delete(conn: &Connection, id: &str) -> AppResult<()> {
    let affected = conn.execute("DELETE FROM family_member WHERE id = ?1", [id])?;
    if affected == 0 {
        return Err(AppError::not_found("家庭成员不存在或已被删除。"));
    }
    Ok(())
}

/// 该成员全部报告关联的加密文件相对路径（删除成员/恢复前清理用）。
pub fn report_file_paths(conn: &Connection, member_id: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT f.encrypted_path FROM report_file f
         JOIN medical_report r ON r.id = f.report_id
         WHERE r.member_id = ?1",
    )?;
    let rows = stmt.query_map([member_id], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}
