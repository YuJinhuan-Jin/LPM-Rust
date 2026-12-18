//! `lpm-info` 模块：§2.1 info / inf（查询软件包详情，无需 root）

use lpm_core::ops;
use lpm_modules::{apply_flags, parse_args, run_module};

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let args = parse_args(&argv)?;
        if args.flags.help {
            lpm_core::out::raw("用法: lpm info <包名>");
            lpm_core::out::raw("    查询软件包详情。等价原生命令:");
            lpm_core::out::raw("      zypper info <包名>   /   pacman -Si <包名>");
            return Ok(());
        }
        let mut ctx = ctx.clone();
        apply_flags(&mut ctx, &args.flags);
        if args.positional.len() > 1 {
            return Err(lpm_core::error::usage(
                "info 只接受一个包名。",
                "用法: lpm info <包名>",
            ));
        }
        let pkg = args.positional.first().cloned().unwrap_or_default();
        ops::info(&ctx, &pkg)
    });
}
