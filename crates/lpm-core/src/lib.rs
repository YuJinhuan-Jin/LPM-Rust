//! lpm-rs 核心库
//!
//! 规格书依据: `lpm (Linux Packages Manager) 项目总规格书 v0.1-spec-merged` (2026-12-15)
//!
//! 本 crate 承载 lpm-rs 主程序与全部功能模块共享的代码：
//!
//! - [`detect`] / [`osinfo`] —— §3 探测层与系统画像
//! - [`config`] —— §3.5 `/etc/lpm.d/config.toml` 读写（原子替换 + flock）
//! - [`exec`] —— §5.1 三层执行模型（前台直 exec / 单向管道 / 事后解析）
//! - [`pty`] —— 层1 的 PTY 桥（原生 UI 面对真终端，输出同时留档）
//! - [`logging`] —— §2.1 操作日志（`/var/lpm/log/`）
//! - [`backend`] —— §4 语义矩阵的 zypper 与 pacman 实现
//! - [`ops`] —— §2.1 核心动词的跨后端编排
//! - [`help`] —— §7.3 动态 HELP 与能力检测
//! - [`manifest`] —— §7.4 版本清单（`manifest.toml` 的生成与缺失模块扫描）
//! - [`sha256`] —— 文件校验用的 SHA-256
//!
//! 四条宪法（§0）在代码中的落点：
//! 1. 简化但不遮蔽 —— 错误提示展示等价原生命令
//! 2. 宁可拒绝，不可静默降级 —— 语义不匹配一律教育式拒绝
//! 3. 删除/系统级操作默认保守 —— 危险操作显式旗标 + 二次确认
//! 4. 翻译包管理动词，不翻译系统管理哲学

pub mod backend;
pub mod config;
pub mod confirm;
pub mod ctx;
pub mod detect;
pub mod error;
pub mod exec;
pub mod help;
pub mod logging;
pub mod manifest;
pub mod ops;
pub mod osinfo;
pub mod out;
pub mod pager;
pub mod pty;
pub mod sha256;
pub mod term;

/// lpm-rs 版本号（编译期注入，§9.3 版本号单一来源）
///
/// **软件内版本号**：`<前缀><cargo 版本>`
/// - RC / 开发版：`rc-0.1.0`
/// - 正式版：`0.1.0`
///
/// 短哈希属于**构建标识**（`rc-0.1.0-<短哈希>`），只出现在构建产物文件名
/// 与 [`build_id`] 里，不进软件内版本号。
pub fn version() -> &'static str {
    use std::sync::OnceLock;
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| {
        let base = env!("CARGO_PKG_VERSION");
        // 年份版本制（§1.3）：`26.1.0` → `26.1`；补丁位 `26.1.1` 原样保留
        let trimmed = match option_env!("LPM_VERSION_STYLE") {
            Some("year") => base.strip_suffix(".0").unwrap_or(base),
            _ => base,
        };
        let prefix = option_env!("LPM_VERSION_PREFIX").unwrap_or("rc-");
        format!("{prefix}{trimmed}")
    })
}

/// 完整构建标识：`<版本号>-<短哈希>`，例如 `rc-0.1.0-a1b2c3d4`
///
/// 没有注入短哈希时（开发构建）退化为版本号本身。
pub fn build_id() -> &'static str {
    use std::sync::OnceLock;
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| match BUILD_COMMIT {
        "unknown" | "" => version().to_string(),
        h => format!("{}-{}", version(), h),
    })
}

/// Cargo 原始版本号（完整 semver）
pub const VERSION_CARGO: &str = env!("CARGO_PKG_VERSION");

/// 构建提交号 / 短哈希（由打包脚本通过 `LPM_BUILD_COMMIT` 注入）
pub const BUILD_COMMIT: &str = match option_env!("LPM_BUILD_COMMIT") {
    Some(c) => c,
    None => "unknown",
};

/// 包名（RC 阶段为 `lpm-rs-rc`，与正式版 `lpm-rs` 互斥）
pub const PACKAGE_NAME: &str = match option_env!("LPM_PACKAGE_NAME") {
    Some(c) => c,
    None => "lpm-rs-rc",
};

/// §7.2 核心模块安装目录（模块调用使用绝对路径，禁止通过 PATH 查找）
///
/// RC 包用独立目录 `/usr/lib/lpm-rs-rc`，与正式版 `/usr/lib/lpm-rs` 隔离；
/// 由打包脚本通过 `LPM_LIB_DIR_DEFAULT` 注入。
pub const LIB_DIR_DEFAULT: &str = match option_env!("LPM_LIB_DIR_DEFAULT") {
    Some(c) => c,
    None => "/usr/lib/lpm-rs",
};

/// §3.5 系统配置文件路径
pub const CONFIG_PATH_DEFAULT: &str = "/etc/lpm.d/config.toml";

/// §3.5 系统配置目录
pub const CONFIG_DIR_DEFAULT: &str = "/etc/lpm.d";

/// §3.5 卸载交接文件（`.packsave`）
pub const CONFIG_PACKSAVE_SUFFIX: &str = ".packsave";

/// §7.4 恢复源（GitHub 仓库 `/exes` 目录）。默认为空，
/// 必须由 `/etc/lpm.d/config.toml` 的 `[recovery].source` 提供 —— §7.4 明令
/// “禁止硬编码 GitHub 直连”。
pub const RECOVERY_SOURCE_DEFAULT: &str = "";

/// 当前是否以 root 运行（§2.5 权限矩阵判定）
pub fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// 读取模块安装目录（开发模式可用 `LPM_LIB_DIR` 覆盖）
pub fn lib_dir() -> std::path::PathBuf {
    match std::env::var_os("LPM_LIB_DIR") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => std::path::PathBuf::from(LIB_DIR_DEFAULT),
    }
}

/// 读取系统配置文件路径（开发模式可用 `LPM_CONFIG` 覆盖）
pub fn config_path() -> std::path::PathBuf {
    match std::env::var_os("LPM_CONFIG") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => std::path::PathBuf::from(CONFIG_PATH_DEFAULT),
    }
}
