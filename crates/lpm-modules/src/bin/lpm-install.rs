//! `lpm-install` 模块：§2.1 install / in

use lpm_core::ops;
use lpm_modules::{apply_flags, parse_args, run_module};

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let args = parse_args(&argv)?;
        if args.flags.help {
            lpm_core::out::raw("用法: lpm install <包名...>");
            lpm_core::out::raw("    安装软件包（空格分隔多包）。等价原生命令:");
            lpm_core::out::raw("      zypper in <包名...>   /   pacman -S <包名...>");
            return Ok(());
        }
        let mut ctx = ctx.clone();
        apply_flags(&mut ctx, &args.flags);
        ops::install(&ctx, args.positional)
    });
}
