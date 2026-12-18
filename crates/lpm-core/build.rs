//! 构建期环境注入
//!
//! 打包脚本在 `cargo build` 前设置下面几个变量，这里把它们变成
//! 编译期常量（`cargo:rustc-env`），并声明 `rerun-if-env-changed`，
//! 保证变量一变就重新编译（否则 `option_env!` 会读到旧值）。
//!
//! | 变量 | 作用 | 本目录默认值 |
//! |---|---|---|
//! | `LPM_BUILD_COMMIT` | 短哈希（构建标识） | 无（未注入时显示 `unknown`） |
//! | `LPM_VERSION_PREFIX` | 版本前缀 | `rc-` |
//! | `LPM_VERSION_STYLE` | 版本展示形态 | `semver`（完整显示 `0.1.0`） |
//! | `LPM_PACKAGE_NAME` | 包名 | `lpm-rs-rc` |
//! | `LPM_LIB_DIR_DEFAULT` | 模块安装目录 | `/usr/lib/lpm-rs-rc` |

/// 本目录（RC / 开发版）的默认值
const DEFAULTS: [(&str, &str); 4] = [
    ("LPM_VERSION_PREFIX", "rc-"),
    ("LPM_VERSION_STYLE", "semver"),
    ("LPM_PACKAGE_NAME", "lpm-rs-rc"),
    ("LPM_LIB_DIR_DEFAULT", "/usr/lib/lpm-rs-rc"),
];

fn main() {
    for (key, default) in DEFAULTS {
        println!("cargo:rerun-if-env-changed={key}");
        let value = std::env::var(key).unwrap_or_else(|_| default.to_string());
        // 空值也要注入（正式版的前缀就是空串）
        println!("cargo:rustc-env={key}={value}");
    }
    println!("cargo:rerun-if-env-changed=LPM_BUILD_COMMIT");
    if let Ok(v) = std::env::var("LPM_BUILD_COMMIT") {
        if !v.is_empty() {
            println!("cargo:rustc-env=LPM_BUILD_COMMIT={v}");
        }
    }
}
