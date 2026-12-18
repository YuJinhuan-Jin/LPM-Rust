//! `lpm-manifest`：扫描模块目录，生成 §7.4 文件恢复用的版本清单
//!
//! ```text
//! lpm-manifest <模块目录> [--output <清单文件>]
//! ```
//!
//! 生成格式：
//! ```text
//! version = "26.1"
//! arch = "x86_64-gnu"
//! file = "lpm-install 3f2a... 12345"
//! ```

use lpm_core::manifest;
use lpm_core::sha256::sha256_file;
use std::path::PathBuf;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut dir: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--output" | "-o" => {
                output = argv.get(i + 1).map(PathBuf::from);
                i += 2;
            }
            "-h" | "--help" => {
                println!("用法: lpm-manifest <模块目录> [--output <清单文件>]");
                return;
            }
            other => {
                dir = Some(PathBuf::from(other));
                i += 1;
            }
        }
    }

    let Some(dir) = dir else {
        eprintln!("用法: lpm-manifest <模块目录> [--output <清单文件>]");
        std::process::exit(2);
    };

    let names: Vec<String> = manifest::CORE_MODULES
        .iter()
        .map(|s| s.to_string())
        .collect();

    let mut out = String::new();
    out.push_str(&format!("version = \"{}\"\n", lpm_core::version()));
    out.push_str(&format!("arch = \"{}\"\n", lpm_core::manifest::arch_name()));
    let mut missing = 0;
    for name in &names {
        let path = dir.join(name);
        if !path.is_file() {
            eprintln!("跳过（不存在）: {name}");
            missing += 1;
            continue;
        }
        match sha256_file(&path) {
            Ok(sha) => {
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                out.push_str(&format!("file = \"{name} {sha} {size}\"\n"));
            }
            Err(e) => eprintln!("跳过（读取失败）: {name}: {e}"),
        }
    }

    match output {
        Some(p) => {
            if let Err(e) = std::fs::write(&p, &out) {
                eprintln!("写入 {} 失败: {e}", p.display());
                std::process::exit(1);
            }
            println!("已生成清单: {}", p.display());
        }
        None => print!("{out}"),
    }
    if missing > 0 {
        eprintln!("提示: {missing} 个模块缺失，清单里没有它们的条目。");
    }
}
