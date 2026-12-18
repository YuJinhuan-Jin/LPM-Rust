//! §6 退出码规范：统一语义码 → lpm 对外退出码 → Rust 错误码
//!
//! §6.2 每后端内置 rc → 语义映射，主程序只认统一语义：
//! `OK / NOT_FOUND / ERROR / INTERRUPTED / PARTIAL / USAGE`
//!
//! §6.3 Rust 版补充错误码（`--help-codes` 必须写出）：
//! `E_ROOT_REQUIRED / E_MODULE_MISSING / E_NOT_IMPLEMENTED / E_UNSUPPORTED_SYSTEM`
//!
//! 退出码分配约定：
//! - `0..=4` 与 `130` 严格占用 §6.2 对外退出码表；
//! - §6.3 的 lpm 专属错误码使用 `10..=13` 独立区段，避免与 §6.2 撞号。

use std::fmt;

/// §6.2 对外退出码表
pub mod exit {
    /// 成功
    pub const EX_OK: i32 = 0;
    /// 一般错误
    pub const EX_ERROR: i32 = 1;
    /// 用法错误 / 互斥旗标 / 未知命令
    pub const EX_USAGE: i32 = 2;
    /// 包不存在
    pub const EX_NOT_FOUND: i32 = 3;
    /// 部分完成（仓库跳过等）
    pub const EX_PARTIAL: i32 = 4;
    /// 用户中断
    pub const EX_INTERRUPTED: i32 = 130;
}

/// §6.3 Rust 版 lpm 专属错误码（独立区段 10..=13）
pub mod code {
    /// 需要 root 但当前非 root
    pub const E_ROOT_REQUIRED: i32 = 10;
    /// 核心模块 ELF 缺失
    pub const E_MODULE_MISSING: i32 = 11;
    /// 占位模块 / 功能未实现
    pub const E_NOT_IMPLEMENTED: i32 = 12;
    /// 当前发行版不在白名单
    pub const E_UNSUPPORTED_SYSTEM: i32 = 13;
}

/// §6.2 统一语义码
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Semantic {
    Ok,
    NotFound,
    Error,
    Interrupted,
    Partial,
    Usage,
}

impl Semantic {
    /// 语义码 → §6.2 对外退出码
    pub fn exit_code(self) -> i32 {
        match self {
            Semantic::Ok => exit::EX_OK,
            Semantic::NotFound => exit::EX_NOT_FOUND,
            Semantic::Error => exit::EX_ERROR,
            Semantic::Interrupted => exit::EX_INTERRUPTED,
            Semantic::Partial => exit::EX_PARTIAL,
            Semantic::Usage => exit::EX_USAGE,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Semantic::Ok => "OK",
            Semantic::NotFound => "NOT_FOUND",
            Semantic::Error => "ERROR",
            Semantic::Interrupted => "INTERRUPTED",
            Semantic::Partial => "PARTIAL",
            Semantic::Usage => "USAGE",
        }
    }
}

/// lpm 统一错误类型。
///
/// 宪法二（宁可拒绝，不可静默降级）：每个错误都必须携带**可执行的指路信息**
/// （等价原生命令或替代动词），而不是只说一句“失败了”。
#[derive(Debug, Clone)]
pub enum LpmError {
    /// §2.5 需要 root 但当前非 root
    RootRequired { command: String },
    /// §7.2 核心模块 ELF 缺失
    ModuleMissing { module: String, path: String },
    /// §6.3 占位模块 / 功能未实现
    NotImplemented { what: String, note: String },
    /// §3.5 / §6.3 当前发行版不在白名单
    UnsupportedSystem { detail: String },
    /// 用法错误（§6.2 EX_USAGE）
    Usage { msg: String, hint: String },
    /// 包不存在（§6.2 EX_NOT_FOUND）
    NotFound { msg: String, hint: String },
    /// 后端执行失败（§6.2 EX_ERROR）
    Backend { msg: String, hint: String },
    /// 部分完成（§6.2 EX_PARTIAL）
    Partial { msg: String, hint: String },
    /// 用户中断（§6.2 EX_INTERRUPTED）
    Interrupted,
    /// §2.4 透传槽：原样转发后端退出码
    NativeExit { rc: i32 },
    /// 本地 IO 失败
    Io { msg: String },
}

impl LpmError {
    /// 错误码 → 退出码
    pub fn exit_code(&self) -> i32 {
        match self {
            LpmError::RootRequired { .. } => code::E_ROOT_REQUIRED,
            LpmError::ModuleMissing { .. } => code::E_MODULE_MISSING,
            LpmError::NotImplemented { .. } => code::E_NOT_IMPLEMENTED,
            LpmError::UnsupportedSystem { .. } => code::E_UNSUPPORTED_SYSTEM,
            LpmError::Usage { .. } => exit::EX_USAGE,
            LpmError::NotFound { .. } => exit::EX_NOT_FOUND,
            LpmError::Backend { .. } => exit::EX_ERROR,
            LpmError::Partial { .. } => exit::EX_PARTIAL,
            LpmError::Interrupted => exit::EX_INTERRUPTED,
            LpmError::NativeExit { rc } => *rc,
            LpmError::Io { .. } => exit::EX_ERROR,
        }
    }

    /// §6.3 错误码符号名（`--help-codes` 输出用）
    pub fn code_name(&self) -> &'static str {
        match self {
            LpmError::RootRequired { .. } => "E_ROOT_REQUIRED",
            LpmError::ModuleMissing { .. } => "E_MODULE_MISSING",
            LpmError::NotImplemented { .. } => "E_NOT_IMPLEMENTED",
            LpmError::UnsupportedSystem { .. } => "E_UNSUPPORTED_SYSTEM",
            LpmError::Usage { .. } => "EX_USAGE",
            LpmError::NotFound { .. } => "EX_NOT_FOUND",
            LpmError::Backend { .. } => "EX_ERROR",
            LpmError::Partial { .. } => "EX_PARTIAL",
            LpmError::Interrupted => "EX_INTERRUPTED",
            LpmError::NativeExit { .. } => "EX_NATIVE",
            LpmError::Io { .. } => "EX_ERROR",
        }
    }

    /// 主错误文案（`[X] ...` 行）
    pub fn message(&self) -> String {
        match self {
            LpmError::RootRequired { command } => format!(
                "该操作需要管理员权限，当前不是 root。\n    请使用: sudo lpm {command}"
            ),
            LpmError::ModuleMissing { module, path } => format!(
                "核心模块缺失: {module}（期望位置 {path}）\n    请用包管理器重装 lpm-rs 以补齐模块（自动恢复工具 1.x 提供）"
            ),
            LpmError::NotImplemented { what, note } => format!("{what}\n    {note}"),
            LpmError::UnsupportedSystem { detail } => detail.to_string(),
            LpmError::Usage { msg, .. } => msg.clone(),
            LpmError::NotFound { msg, .. } => msg.clone(),
            LpmError::Backend { msg, .. } => msg.clone(),
            LpmError::Partial { msg, .. } => msg.clone(),
            LpmError::Interrupted => "操作被中断（SIGINT/SIGTERM）。".to_string(),
            LpmError::NativeExit { rc } => format!("原生命令返回退出码 {rc}。"),
            LpmError::Io { msg } => format!("本地 IO 失败: {msg}"),
        }
    }

    /// 指路信息（`[!] ...` 行）。宪法一：简化但不遮蔽。
    pub fn hint(&self) -> Option<String> {
        match self {
            LpmError::Usage { hint, .. }
            | LpmError::NotFound { hint, .. }
            | LpmError::Backend { hint, .. }
            | LpmError::Partial { hint, .. } => {
                if hint.is_empty() {
                    None
                } else {
                    Some(hint.clone())
                }
            }
            _ => None,
        }
    }
}

impl fmt::Display for LpmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for LpmError {}

impl From<std::io::Error> for LpmError {
    fn from(e: std::io::Error) -> Self {
        LpmError::Io { msg: e.to_string() }
    }
}

pub type Result<T> = std::result::Result<T, LpmError>;

/// 便捷构造
pub fn usage(msg: impl Into<String>, hint: impl Into<String>) -> LpmError {
    LpmError::Usage {
        msg: msg.into(),
        hint: hint.into(),
    }
}

pub fn not_found(msg: impl Into<String>, hint: impl Into<String>) -> LpmError {
    LpmError::NotFound {
        msg: msg.into(),
        hint: hint.into(),
    }
}

pub fn backend_err(msg: impl Into<String>, hint: impl Into<String>) -> LpmError {
    LpmError::Backend {
        msg: msg.into(),
        hint: hint.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_exit_codes_match_spec_table() {
        // §6.2 对外退出码表
        assert_eq!(Semantic::Ok.exit_code(), 0);
        assert_eq!(Semantic::Error.exit_code(), 1);
        assert_eq!(Semantic::Usage.exit_code(), 2);
        assert_eq!(Semantic::NotFound.exit_code(), 3);
        assert_eq!(Semantic::Partial.exit_code(), 4);
        assert_eq!(Semantic::Interrupted.exit_code(), 130);
    }

    #[test]
    fn rust_error_codes_do_not_collide_with_exit_table() {
        let codes = [
            code::E_ROOT_REQUIRED,
            code::E_MODULE_MISSING,
            code::E_NOT_IMPLEMENTED,
            code::E_UNSUPPORTED_SYSTEM,
        ];
        for c in codes {
            assert!(
                (10..=13).contains(&c),
                "§6.3 错误码必须落在 10..=13，实际 {c}"
            );
            assert!(
                !matches!(c, 0 | 1 | 2 | 3 | 4 | 130),
                "§6.3 错误码与 §6.2 退出码撞号: {c}"
            );
        }
    }

    #[test]
    fn error_carries_actionable_hint() {
        let e = not_found("包不存在", "请用 lpm se 搜索");
        assert_eq!(e.exit_code(), 3);
        assert_eq!(e.hint().as_deref(), Some("请用 lpm se 搜索"));
    }
}
