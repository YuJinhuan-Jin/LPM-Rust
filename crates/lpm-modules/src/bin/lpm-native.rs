//! `lpm-native` 模块：§2.4 透传槽
//!
//! ⚠️ 本模块**不做任何旗标解析**（等价于 clap 的 `trailing_var_arg` +
//! `allow_hyphen_values`）：`lpm native -Syu --dbase /tmp` 里的每一个参数
//! 都必须原样转发给后端原生包管理器。

use lpm_core::ops;
use lpm_modules::run_module;

fn main() {
    run_module(|ctx| {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        if argv.iter().any(|a| a == "--help" || a == "-h") && argv.len() == 1 {
            lpm_core::out::raw("用法: lpm native <args...>");
            lpm_core::out::raw("    透传槽：把参数原样转发给当前后端的原生包管理器。");
            lpm_core::out::raw("    例: lpm native ps        → zypper ps");
            lpm_core::out::raw("        lpm native -Syu      → pacman -Syu");
            return Ok(());
        }
        ops::native(ctx, argv)
    });
}
