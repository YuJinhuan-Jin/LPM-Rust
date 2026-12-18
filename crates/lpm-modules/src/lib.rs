//! lpm-rs 功能模块公共库
//!
//! §7.2 目录布局：每个核心动词是一个独立 ELF，由主程序用 Unix `exec` 交接
//! （参数 / stdio / 退出码）。模块之间不共享进程状态，只通过环境变量传递上下文。

use lpm_core::ctx::Ctx;
use lpm_core::error::{usage, Result};
use lpm_core::out;

/// 模块级旗标
#[derive(Debug, Clone, Default)]
pub struct ModuleFlags {
    pub dry_run: bool,
    pub yes: bool,
    pub verbose: bool,
    pub help: bool,
}

/// 模块参数解析结果
#[derive(Debug, Clone, Default)]
pub struct ModuleArgs {
    /// 位置参数（包名 / 关键字）
    pub positional: Vec<String>,
    /// 旗标
    pub flags: ModuleFlags,
}

/// 解析模块参数
///
/// 允许命令级重复全局旗标（`lpm install foo --dry-run` 这类常见写法），
/// 但**不认识**的旗标一律报错 —— 绝不静默忽略。
pub fn parse_args(argv: &[String]) -> Result<ModuleArgs> {
    let mut out_args = ModuleArgs::default();
    let mut only_positional = false;
    for a in argv {
        if only_positional {
            out_args.positional.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--" => only_positional = true,
            "--dry-run" => out_args.flags.dry_run = true,
            "--yes" => out_args.flags.yes = true,
            "--verbose" => out_args.flags.verbose = true,
            "-h" | "--help" => out_args.flags.help = true,
            "--color" | "--no-color" => {}
            _ if a.starts_with('-') && a.len() > 1 => {
                return Err(usage(
                    format!("未知旗标: {a}"),
                    "该命令不认识这个旗标；lpm --help 查看全局旗标。",
                ));
            }
            _ => out_args.positional.push(a.clone()),
        }
    }
    Ok(out_args)
}

/// 解析 `rolling` 模块的旗标
pub fn parse_rolling_args(argv: &[String]) -> Result<(ModuleArgs, lpm_core::backend::RollOpts)> {
    let mut opts = lpm_core::backend::RollOpts::default();
    let mut rest = ModuleArgs::default();
    let mut only_positional = false;
    for a in argv {
        if only_positional {
            rest.positional.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--" => only_positional = true,
            "-u" | "--update" => opts.update = true,
            "--user" => opts.user = true,
            "--rebuild" => opts.rebuild = true,
            "--dry-run" => rest.flags.dry_run = true,
            "--yes" => rest.flags.yes = true,
            "--verbose" => rest.flags.verbose = true,
            "-h" | "--help" => rest.flags.help = true,
            "--color" | "--no-color" => {}
            _ if a.starts_with('-') && a.len() > 1 => {
                return Err(usage(
                    format!("未知旗标: {a}"),
                    "rolling 只认识 -u/--update、--user、--rebuild。",
                ));
            }
            _ => rest.positional.push(a.clone()),
        }
    }
    Ok((rest, opts))
}

/// 模块入口：装配上下文 → 执行 → 映射退出码
pub fn run_module<F>(f: F) -> !
where
    F: FnOnce(&Ctx) -> Result<()>,
{
    // 信号兜底：被 SIGINT/SIGTERM 打断时先恢复终端，再以 130 / 143 退出
    // （层 1 走 PTY 桥期间终端是弱 raw 模式，必须还原）
    lpm_core::term::install_signal_guard();
    let ctx = match Ctx::from_env() {
        Ok(c) => c,
        Err(e) => {
            out::report_error(&e);
            std::process::exit(e.exit_code());
        }
    };
    match f(&ctx) {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            out::report_error(&e);
            std::process::exit(e.exit_code());
        }
    }
}

/// 把模块级旗标合并进上下文
pub fn apply_flags(ctx: &mut Ctx, flags: &ModuleFlags) {
    if flags.dry_run {
        ctx.dry_run = true;
    }
    if flags.yes {
        ctx.yes = true;
    }
    if flags.verbose {
        ctx.verbose = true;
        out::set_verbose(true);
    }
}
