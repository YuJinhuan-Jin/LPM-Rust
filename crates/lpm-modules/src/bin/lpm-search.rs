//! `lpm-search` 模块：§2.1 search / se（搜索软件包）

use lpm_core::ops;
use lpm_modules::{apply_flags, parse_args, run_module};

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let args = parse_args(&argv)?;
        if args.flags.help {
            lpm_core::out::raw("用法: lpm search <关键字>");
            lpm_core::out::raw("    搜索软件包。等价原生命令:");
            lpm_core::out::raw("      zypper se <关键字>   /   pacman -Ss <关键字>");
            return Ok(());
        }
        let mut ctx = ctx.clone();
        apply_flags(&mut ctx, &args.flags);
        if args.positional.len() > 1 {
            return Err(lpm_core::error::usage(
                "search 只接受一个关键字。",
                "用法: lpm search <关键字>",
            ));
        }
        let kw = args.positional.first().cloned().unwrap_or_default();
        ops::search(&ctx, &kw)
    });
}
