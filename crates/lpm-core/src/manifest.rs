//! §7.4 版本清单：核心模块名单 + 校验清单文件
//!
//! 清单文件 `manifest.toml` 由 `lpm-manifest` 工具在打包阶段生成：
//!
//! ```text
//! version = "26.1"
//! arch = "x86_64-gnu"
//! file = "lpm-install 3f2a... 12345"
//! ```
//!
//! 没有清单文件时，模块缺失仍能被扫出来（用内置名单），
//! 只是无法做 SHA256 校验 —— 此时按 §7.4 的“校验开关”明确告知用户。

use crate::sha256::sha256_file;
use std::path::{Path, PathBuf};

/// §7.2 核心功能模块 ELF 名单
pub const CORE_MODULES: [&str; 8] = [
    "lpm-install",
    "lpm-remove",
    "lpm-update-system",
    "lpm-rolling",
    "lpm-refresh",
    "lpm-info",
    "lpm-search",
    "lpm-native",
];

/// 清单文件名
pub const MANIFEST_FILE: &str = "manifest.toml";

/// 清单里的一个文件条目
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

/// 版本清单
#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub version: String,
    pub arch: String,
    pub files: Vec<FileEntry>,
}

impl Manifest {
    /// 按名字查找条目
    pub fn find(&self, name: &str) -> Option<&FileEntry> {
        self.files.iter().find(|f| f.name == name)
    }
}

/// 清单文件路径
pub fn manifest_path(lib_dir: &Path) -> PathBuf {
    lib_dir.join(MANIFEST_FILE)
}

/// 读取清单；文件不存在返回 `None`
pub fn load(lib_dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(manifest_path(lib_dir)).ok()?;
    Some(parse(&text))
}

/// 解析清单文本
pub fn parse(text: &str) -> Manifest {
    let mut m = Manifest::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"');
        match key {
            "version" => m.version = val.to_string(),
            "arch" => m.arch = val.to_string(),
            "file" => {
                let mut it = val.split_whitespace();
                let (Some(name), Some(sha)) = (it.next(), it.next()) else {
                    continue;
                };
                let size = it.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                m.files.push(FileEntry {
                    name: name.to_string(),
                    sha256: sha.to_string(),
                    size,
                });
            }
            _ => {}
        }
    }
    m
}

/// 架构目录名（§7.4 的 `exes/x86_64-gnu/26.1/...`）
///
/// 与恢复源的目录结构一一对应；`lpm-manifest` 生成清单时也用它。
pub fn arch_name() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64-gnu"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-gnu"
    } else if cfg!(target_arch = "arm") {
        "arm-gnueabihf"
    } else {
        "unknown"
    }
}

/// 扫描模块目录，找出**缺失**的核心模块
///
/// 返回 `(缺失模块名, 已存在模块名)`
pub fn scan_missing(lib_dir: &Path) -> (Vec<String>, Vec<String>) {
    let mut missing = Vec::new();
    let mut present = Vec::new();
    for m in CORE_MODULES {
        let p = lib_dir.join(m);
        if p.is_file() {
            present.push(m.to_string());
        } else {
            missing.push(m.to_string());
        }
    }
    (missing, present)
}

/// 校验文件的 SHA256
pub fn verify(path: &Path, expected: &str) -> bool {
    match sha256_file(path) {
        Ok(actual) => actual.eq_ignore_ascii_case(expected),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest_text() {
        let text =
            "version = \"26.1\"\narch = \"x86_64-gnu\"\nfile = \"lpm-install abc123 4096\"\n";
        let m = parse(text);
        assert_eq!(m.version, "26.1");
        assert_eq!(m.arch, "x86_64-gnu");
        assert_eq!(m.files.len(), 1);
        assert_eq!(m.find("lpm-install").unwrap().size, 4096);
    }

    #[test]
    fn core_module_list_matches_spec_layout() {
        // §7.2 目录布局里的核心模块
        for m in [
            "lpm-install",
            "lpm-remove",
            "lpm-update-system",
            "lpm-rolling",
            "lpm-refresh",
            "lpm-info",
            "lpm-search",
            "lpm-native",
        ] {
            assert!(CORE_MODULES.contains(&m), "缺少模块 {m}");
        }
        assert_eq!(CORE_MODULES.len(), 8);
    }
}
