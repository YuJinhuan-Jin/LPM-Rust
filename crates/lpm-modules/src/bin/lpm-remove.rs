//! `lpm-remove` 模块：§2.1 remove / rm（只删指定包，不连带清理依赖）

use lpm_core::ops;
use lpm_modules::{apply_flags, parse_args, run_module};

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let args = parse_args(&argv)?;
        if args.flags.help {
            lpm_core::out::raw("用法: lpm remove <包名...>");
            lpm_core::out::raw("    卸载软件包，只删指定包本身，不连带清理依赖。等价原生命令:");
            lpm_core::out::raw("      zypper rm -R <包名...>   /   pacman -R <包名...>");
            return Ok(());
        }
        let mut ctx = ctx.clone();
        apply_flags(&mut ctx, &args.flags);
        ops::remove(&ctx, args.positional)
    });
}
