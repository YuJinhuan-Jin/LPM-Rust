//! 输出层（对应 Shell 版 `say()/say_err()/say_warn()/say_info()/say_hint()/say_debug()`）
//!
//! 约定：
//! - `[X]` 错误（stderr）
//! - `[!]` 提示 / 指路（stderr，Shell 版里 `[!]` 同时用于 warn 与 hint）
//! - `[i]` 一般信息（stdout）
//! - `[d]` 调试信息（stdout，仅 `--verbose`）
//!
//! §2.2 `--color/--no-color`：auto（TTY 时上色） / always / never。

use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// 颜色模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// 按 TTY 自动判断
    Auto,
    /// 始终上色
    Always,
    /// 从不上色
    Never,
}

impl ColorMode {
    pub fn parse(s: &str) -> Option<ColorMode> {
        match s {
            "auto" => Some(ColorMode::Auto),
            "always" | "yes" | "on" => Some(ColorMode::Always),
            "never" | "no" | "off" => Some(ColorMode::Never),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ColorMode::Auto => "auto",
            ColorMode::Always => "always",
            ColorMode::Never => "never",
        }
    }
}

static COLOR_MODE: AtomicU8 = AtomicU8::new(0); // 0=auto 1=always 2=never
static VERBOSE: AtomicBool = AtomicBool::new(false);

pub fn set_color_mode(mode: ColorMode) {
    COLOR_MODE.store(
        match mode {
            ColorMode::Auto => 0,
            ColorMode::Always => 1,
            ColorMode::Never => 2,
        },
        Ordering::Relaxed,
    );
}

pub fn set_verbose(on: bool) {
    VERBOSE.store(on, Ordering::Relaxed);
}

pub fn is_verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

/// 是否输出颜色
pub fn color_enabled() -> bool {
    match COLOR_MODE.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => crate::term::is_tty(crate::term::STDOUT_FILENO),
    }
}

fn paint(code: &str, text: &str) -> String {
    if color_enabled() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// 一般信息（stdout）
pub fn info(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", paint("36", &format!("[i] {msg}")));
}

/// 提示 / 指路（stderr）
///
/// 宪法一：简化但不遮蔽 —— 指路信息必须告诉用户下一步该敲什么。
pub fn hint(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{}", paint("33", &format!("[!] {msg}")));
}

/// 警告（stderr）
pub fn warn(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{}", paint("33", &format!("[!] {msg}")));
}

/// 错误（stderr）
pub fn error(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{}", paint("31", &format!("[X] {msg}")));
}

/// 调试信息（stdout，仅 `--verbose`）
pub fn debug(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    if is_verbose() {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", paint("90", &format!("[d] {msg}")));
    }
}

/// 原样输出（stdout），用于透传后端输出
pub fn raw(line: impl AsRef<str>) {
    let line = line.as_ref();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
}

/// 原样输出到 stderr
pub fn raw_err(line: impl AsRef<str>) {
    let line = line.as_ref();
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{line}");
}

/// 打印错误 + 指路（LpmError 的统一呈现）
pub fn report_error(e: &crate::error::LpmError) {
    error(e.message());
    if let Some(h) = e.hint() {
        hint(&h);
    }
}

/// 打印一段带 `    | ` 前缀的上下文（§5.1 层3 事后解析）
pub fn context_block(text: &str, max_lines: usize) {
    let mut n = 0usize;
    for line in text.lines() {
        if n >= max_lines {
            break;
        }
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        raw_err(format!("    | {line}"));
        n += 1;
    }
}
