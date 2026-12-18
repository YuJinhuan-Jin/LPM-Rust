//! `lpm-refresh` 模块：§2.1 refresh / ref（刷新仓库元数据）

use lpm_core::ops;
use lpm_modules::{apply_flags, parse_args, run_module};

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let args = parse_args(&argv)?;
        if args.flags.help {
            lpm_core::out::raw("用法: lpm refresh");
            lpm_core::out::raw("    刷新仓库元数据。等价原生命令:");
            lpm_core::out::raw(
                "      zypper ref   /   pacman -Sy（会强警告 partial upgrade 风险）",
            );
            return Ok(());
        }
        let mut ctx = ctx.clone();
        apply_flags(&mut ctx, &args.flags);
        ops::refresh(&ctx)
    });
}
