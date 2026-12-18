//! `lpm-update-system` 模块：§2.1 update-system / up（固定发行版同版本更新）

use lpm_core::ops;
use lpm_modules::{apply_flags, parse_args, run_module};

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let args = parse_args(&argv)?;
        if args.flags.help {
            lpm_core::out::raw("用法: lpm update-system");
            lpm_core::out::raw(
                "    固定发行版的同版本更新。滚动发行版会被教育式拒绝并指路 lpm rol。",
            );
            lpm_core::out::raw("    等价原生命令: zypper up   /   pacman -Syu");
            return Ok(());
        }
        let mut ctx = ctx.clone();
        apply_flags(&mut ctx, &args.flags);
        ops::update_system(&ctx)
    });
}
