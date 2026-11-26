//! 康迹 HealthTrace —— 明文副本导出工具（数据所有者本地查看用）
//!
//! 运行（在 src-tauri 目录）：
//!   cargo run --release --example export_plain -- "主密码" "C:\temp\healthtrace_plain.db"
//!
//! 也可用环境变量传密码，避免留在命令行历史：
//!   $env:HT_PASSWORD="主密码"; cargo run --release --example export_plain -- "" "C:\temp\healthtrace_plain.db"
//!
//! 数据目录默认取 %APPDATA%\com.healthtrace.desktop，可用 HT_DATA_DIR 覆盖。
//! 警告：输出是未加密明文，含全部健康数据；用完请用可靠方式彻底删除。

use health_trace_lib::services::export_service;
use std::env;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();

    let password = env::var("HT_PASSWORD").unwrap_or_else(|_| {
        args.first()
            .cloned()
            .unwrap_or_default()
    });
    if password.is_empty() {
        eprintln!("用法：cargo run --release --example export_plain -- <主密码> [输出明文.db路径]");
        eprintln!("或先设置 HT_PASSWORD 环境变量，再把第一个参数留空。");
        std::process::exit(2);
    }

    let out_path = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("healthtrace_plain.db"));

    let data_dir = env::var("HT_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let appdata = env::var("APPDATA").expect("无法读取 APPDATA 环境变量");
            PathBuf::from(appdata).join("com.healthtrace.desktop")
        });

    println!("数据目录：{}", data_dir.display());
    println!("输出文件：{}", out_path.display());

    match export_service::export_plain_copy(&data_dir, &password, &out_path) {
        Ok(objects) => {
            println!("导出成功，验证到 {objects} 个数据库对象（表/索引/视图）。");
            println!("请完全退出康迹后再用 Navicat 打开该明文副本。");
            println!("警告：该文件未加密，用完请立即彻底删除，不要留在同步盘或备份目录。");
        }
        Err(err) => {
            eprintln!("导出失败：{err}");
            std::process::exit(1);
        }
    }
}
