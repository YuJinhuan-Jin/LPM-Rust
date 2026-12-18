//! §2.2 全局参数解析
//!
//! ```text
//! lpm [--backend <name>] [--choose|-c] [--dry-run] [--yes|-y] <command> [args...]
//! ```
//!
//! 解析规则：
//! - 全局旗标只出现在**命令之前**；命令之后的参数原样交给命令模块
//!   （§2.4 透传槽尤其重要：`lpm native -Syu` 必须原样转发）
//! - `--` 之后一律视为命令参数

use lpm_core::error::{usage, Result};
use lpm_core::out::ColorMode;

/// 解析结果
#[derive(Debug, Clone, Default)]
pub struct Cli {
    /// `--backend <name>`
    pub backend: Option<String>,
    /// `--choose` / `-c`
    pub choose: bool,
    /// `--dry-run`
    pub dry_run: bool,
    /// `--yes` / `-y`（§3.2：直接映射为后端非交互参数）
    pub yes: bool,
    /// `--verbose`
    pub verbose: bool,
    /// `--color` / `--no-color`
    pub color: Option<ColorMode>,
    /// `-h` / `--help`
    pub help: bool,
    /// `--help-codes`
    pub help_codes: bool,
    /// `-v` / `--version`
    pub version: bool,
    /// `-fr` / `--file-recovery`
    pub file_recovery: bool,
    /// 命令名
    pub command: Option<String>,
    /// 命令参数（原样）
    pub args: Vec<String>,
}

/// 解析命令行
pub fn parse(argv: &[String]) -> Result<Cli> {
    let mut cli = Cli::default();
    let mut i = 0usize;
    let mut rest_mode = false;

    while i < argv.len() {
        let a = argv[i].as_str();

        if rest_mode {
            // `--` 之后：命令名 + 参数
            if cli.command.is_none() {
                cli.command = Some(a.to_string());
            } else {
                cli.args.push(a.to_string());
            }
            i += 1;
            continue;
        }

        match a {
            "--" => {
                rest_mode = true;
                i += 1;
                continue;
            }
            "-h" | "--help" => {
                cli.help = true;
                i += 1;
                continue;
            }
            "--help-codes" => {
                cli.help_codes = true;
                i += 1;
                continue;
            }
            "-v" | "--version" => {
                cli.version = true;
                i += 1;
                continue;
            }
            "-c" | "--choose" => {
                cli.choose = true;
                i += 1;
                continue;
            }
            "--dry-run" => {
                cli.dry_run = true;
                i += 1;
                continue;
            }
            "-y" | "--yes" => {
                // §3.2：--yes/-y 直接映射为后端非交互参数
                cli.yes = true;
                i += 1;
                continue;
            }
            "--verbose" => {
                cli.verbose = true;
                i += 1;
                continue;
            }
            "--color" => {
                cli.color = Some(ColorMode::Always);
                i += 1;
                continue;
            }
            "--no-color" => {
                cli.color = Some(ColorMode::Never);
                i += 1;
                continue;
            }
            "-fr" | "--file-recovery" => {
                cli.file_recovery = true;
                i += 1;
                continue;
            }
            "--backend" => {
                let v = argv.get(i + 1).ok_or_else(|| {
                    usage(
                        "--backend 需要一个后端名。",
                        "用法: lpm --backend <zypper|pacman> <command>",
                    )
                })?;
                cli.backend = Some(v.clone());
                i += 2;
                continue;
            }
            _ if a.starts_with("--backend=") => {
                cli.backend = Some(a["--backend=".len()..].to_string());
                i += 1;
                continue;
            }
            _ if a.starts_with('-') && a.len() > 1 && cli.command.is_none() => {
                return Err(usage(
                    format!("未知旗标: {a}"),
                    "用 lpm --help 查看可用旗标。",
                ));
            }
            _ => {
                // 命令名 / 命令参数
                if cli.command.is_none() {
                    cli.command = Some(a.to_string());
                } else {
                    cli.args.push(a.to_string());
                }
                i += 1;
                continue;
            }
        }
    }

    // §2.2 `--choose` 与 `--backend` 互斥，同给 → 硬错误
    if cli.choose && cli.backend.is_some() {
        return Err(usage(
            "--choose 与 --backend 互斥，不能同时使用。",
            "要么强制交互选择，要么显式指定后端。",
        ));
    }

    Ok(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_global_flags_before_command() {
        let c = parse(&v(&[
            "--backend",
            "pacman",
            "--dry-run",
            "--yes",
            "install",
            "foo",
        ]))
        .unwrap();
        assert_eq!(c.backend.as_deref(), Some("pacman"));
        assert!(c.dry_run);
        assert!(c.yes);
        assert_eq!(c.command.as_deref(), Some("install"));
        assert_eq!(c.args, vec!["foo".to_string()]);
    }

    #[test]
    fn native_passthrough_keeps_hyphen_values() {
        // §2.4：native 之后的参数必须原样转发，不能被主程序吃掉
        let c = parse(&v(&["native", "-Syu", "--dbase", "/tmp/x"])).unwrap();
        assert_eq!(c.command.as_deref(), Some("native"));
        assert_eq!(
            c.args,
            vec![
                "-Syu".to_string(),
                "--dbase".to_string(),
                "/tmp/x".to_string()
            ]
        );
    }

    #[test]
    fn choose_and_backend_are_mutually_exclusive() {
        let e = parse(&v(&["--choose", "--backend", "zypper", "info", "x"])).unwrap_err();
        assert_eq!(e.exit_code(), lpm_core::error::exit::EX_USAGE);
    }

    #[test]
    fn double_dash_stops_flag_parsing() {
        let c = parse(&v(&["info", "--", "--weird-pkg"])).unwrap();
        assert_eq!(c.command.as_deref(), Some("info"));
        assert_eq!(c.args, vec!["--weird-pkg".to_string()]);
    }

    #[test]
    fn backend_equals_form_supported() {
        let c = parse(&v(&["--backend=pacman", "info", "x"])).unwrap();
        assert_eq!(c.backend.as_deref(), Some("pacman"));
    }

    #[test]
    fn file_recovery_flag_parsed() {
        let c = parse(&v(&["-fr"])).unwrap();
        assert!(c.file_recovery);
    }
}
