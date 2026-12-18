//! `lpm-rolling` 模块：§2.1 rolling / rol（滚动发行版同版本全量更新）

use lpm_core::ops;
use lpm_modules::{apply_flags, parse_rolling_args, run_module};

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let (args, opts) = parse_rolling_args(&argv)?;
        if args.flags.help {
            lpm_core::out::raw("用法: lpm rolling [-u|--update] [--user] [--rebuild]");
            lpm_core::out::raw("    滚动发行版的同版本全量更新。等价原生命令:");
            lpm_core::out::raw("      zypper dup   /   pacman -Syu");
            lpm_core::out::raw("");
            lpm_core::out::raw("  -u, --update   SUSE Leap 改好 repo 后执行 zypper dup");
            lpm_core::out::raw("                 （Tumbleweed / Arch 下等价常规滚动更新）");
            lpm_core::out::raw("  --user         仅更新 nix 用户 profile（nix 专属）");
            lpm_core::out::raw("  --rebuild      重建 NixOS 系统配置（nix 专属）");
            return Ok(());
        }
        let mut ctx = ctx.clone();
        apply_flags(&mut ctx, &args.flags);
        ops::rolling(&ctx, opts)
    });
}
