//! lpm-rs 主程序实现
//!
//! 职责边界（§7.2）：主程序只做
//! 1. CLI 解析
//! 2. 读取 `/etc/lpm.d/config.toml`
//! 3. 权限检查
//! 4. 动态帮助生成
//! 5. 任务分发（Unix `exec` 交接参数 / stdio / 退出码）
//!
//! 具体包管理动作一律在 `/usr/lib/lpm-rs/lpm-*` 模块 ELF 中完成。

use lpm_core::ctx::Ctx;
use lpm_core::detect::{BackendKind, Model, SystemProfile};
use lpm_core::error::{usage, LpmError, Result};
use lpm_core::out::{self, ColorMode};
use lpm_core::{config, help};
use std::os::unix::process::CommandExt;
use std::process::Command;

pub mod cli;

/// §2.1 命令 → 需要 root 的清单（§2.5 权限矩阵）
fn needs_root(command: &str) -> bool {
    matches!(
        command,
        "install" | "remove" | "update-system" | "rolling" | "refresh" | "search" | "native"
    )
}

/// 程序入口（`lpm` 与 `lpm-rs` 两个可执行文件共用）
pub fn main_entry() -> ! {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match run(&args) {
        Ok(code) => code,
        Err(e) => {
            out::report_error(&e);
            e.exit_code()
        }
    };
    std::process::exit(code);
}

fn run(args: &[String]) -> Result<i32> {
    let cli = cli::parse(args)?;

    // §2.2 帮助 / 版本 / 退出码表：不需要 root
    if cli.help {
        help::print_help(None);
        return Ok(0);
    }
    if cli.help_codes {
        help::print_help_codes();
        return Ok(0);
    }
    if cli.version {
        out::raw(help::render_version(cli.verbose).trim_end());
        return Ok(0);
    }

    out::set_verbose(cli.verbose);
    if let Some(c) = cli.color {
        out::set_color_mode(c);
    }

    // §7.4 `-fr / --file-recovery`：1.x 才提供
    //
    // 0.x 不做网络栈（§9.1 要求的纯 Rust TLS 下载栈），
    // 也没有公开发布渠道可供「补全缺失模块」—— 与 extra 体系一起放到 1.x。
    if cli.file_recovery {
        return Err(LpmError::NotImplemented {
            what: "`-fr / --file-recovery` 在本版本未实现。".to_string(),
            note: "文件恢复依赖纯 Rust 网络栈（ureq + rustls），将随 1.x 的扩展体系一并提供；\
                   本版本如需补齐核心模块，请用包管理器重装 lpm-rs。"
                .to_string(),
        });
    }

    // 没有命令 → 打印帮助
    let Some(command) = cli.command.clone() else {
        help::print_help(None);
        return Ok(0);
    };

    // §3.1：TUI 已从主线剥离（1.x 起由 extra-tui 扩展提供）
    if command == "tui" || command == "ti" {
        return Err(LpmError::NotImplemented {
            what: "命令 `tui` 已从主线剥离。".to_string(),
            note: "交互式 TUI 将在 1.x 由 extra 扩展体系提供（extra-tui）；主线不再内置 TUI。"
                .to_string(),
        });
    }

    // 未知命令
    let doc = help::lookup(command.as_str()).ok_or_else(|| {
        usage(
            format!("未知命令: {command}"),
            format!("可用命令: {}", help::visible_command_names().join(", ")),
        )
    })?;

    // §2.5 权限矩阵
    if needs_root(doc.name) {
        require_root(doc.name)?;
    }

    // §3.5 配置：存在优先 → .packsave 恢复 → root 初始化
    let (cfg, profile) = prepare_profile(true)?;

    // 需要后端的命令 → §3.4 优先级链裁决
    let backend = if needs_backend(doc.name) {
        Some(resolve_backend(&cli, cfg.as_ref(), &profile)?)
    } else {
        None
    };

    // 组装上下文并交给模块
    let ctx = Ctx {
        backend: backend.unwrap_or(BackendKind::Zypper),
        profile: profile.clone(),
        dry_run: cli.dry_run,
        yes: cli.yes,
        verbose: cli.verbose,
        color: cli.color.unwrap_or(ColorMode::Auto),
        config: cfg,
        config_path: lpm_core::config_path(),
        lib_dir: lpm_core::lib_dir(),
    };

    // 日志目录可用性无需在此检查：
    // 需要 root 的操作在非 root 下已被 E_ROOT_REQUIRED 拦下，
    // 能走到日志那步的一定是 root；不需要 root 的操作（info）不写日志。

    // 任务分发：Unix exec 交接参数 / stdio / 退出码
    let module = doc.module.ok_or_else(|| LpmError::NotImplemented {
        what: format!("命令 `{}` 尚未实现。", doc.name),
        note: "请查看 lpm --help 了解本版本支持的功能。".to_string(),
    })?;
    dispatch(&ctx, module, &cli.args)
}

/// 需要后端才能工作的命令
///
/// `--help` / `--version` / `--help-codes` / `-fr` 在更早的分支就返回了，
/// 走到这里的命令都要落到具体后端（`-fr` 走的是「1.x 才提供」的拒绝分支）。
fn needs_backend(_command: &str) -> bool {
    true
}

/// §2.5 需要 root 的硬拒绝
fn require_root(command: &str) -> Result<()> {
    if lpm_core::is_root() {
        return Ok(());
    }
    Err(LpmError::RootRequired {
        command: command.to_string(),
    })
}

/// §3.5 配置文件准备 + §3.2 系统画像
fn prepare_profile(announce: bool) -> Result<(Option<config::Config>, SystemProfile)> {
    let path = lpm_core::config_path();
    let mut profile = lpm_core::detect::detect_profile();

    // 1. 先查 config.toml：存在 → 直接读取
    if let Some(cfg) = config::load(&path)? {
        if !cfg.config.os.is_empty() {
            profile.distro_id = cfg.config.os.clone();
            // 用配置里的 os 覆盖画像（配置优先）
            if let Some(b) = BackendKind::from_name(cfg.config.pac_man.as_deref().unwrap_or("")) {
                profile.native_backend = Some(b);
            }
        }
        // §6.2：model 可手动覆盖；与发行版默认模型冲突时给出警告
        if let Some(m) = cfg.config.model {
            if let Some(warning) = config::model_conflict(&profile.distro_id, m) {
                out::warn(warning);
            }
            profile.model = m;
        }
        return Ok((Some(cfg), profile));
    }

    // 2. config.toml 缺失 → .packsave 交接（§3.5 初始化优先级第 4 条）
    //
    // 恢复失败（例如 /etc/lpm.d 不可写）不能直接让程序崩掉：
    // §3.5 明确要求非 root 的 info/tui 等命令「先用内置默认与即时探测结果继续运行」。
    match config::restore_packsave(&path) {
        Ok(true) => {
            out::info("已从 config.toml.packsave 恢复配置文件。");
            if let Some(cfg) = config::load(&path)? {
                return Ok((Some(cfg), profile));
            }
        }
        Ok(false) => {}
        Err(e) => {
            out::debug(format!("未能恢复 config.toml.packsave: {e}"));
            out::hint(
                "无法恢复 config.toml.packsave（可能缺少写权限），将使用即时探测结果继续运行。",
            );
        }
    }

    // 3. 非 root：提示以 root 初始化，用内置默认 + 即时探测继续运行
    if !lpm_core::is_root() {
        if announce {
            out::hint("尚未初始化 /etc/lpm.d/config.toml；请以 root 运行一次 lpm 以生成配置。");
        }
        out::debug("当前使用即时探测结果继续运行。");
        return Ok((None, profile));
    }

    // 4. root 初始化
    let cfg = init_config(&mut profile)?;
    Ok((Some(cfg), profile))
}

/// §3.5 root 初始化
fn init_config(profile: &mut SystemProfile) -> Result<config::Config> {
    let path = lpm_core::config_path();

    // 4.1 检测 os-release，仅接收白名单
    let mut os_id = profile.distro_id.clone();
    let mut backend = profile.native_backend;

    if backend.is_none() {
        // 未识别 → 交互式且 root 时弹出选择
        if lpm_core::term::stdin_is_tty() {
            match ask_backend_manual()? {
                Some((os, b)) => {
                    os_id = os;
                    backend = Some(b);
                }
                None => {
                    out::error("您的系统不受支持，请等待后续更新或卸载本软件");
                    return Err(LpmError::UnsupportedSystem {
                        detail: "您的系统不受支持，请等待后续更新或卸载本软件".to_string(),
                    });
                }
            }
        } else {
            out::error("您的系统不受支持，请等待后续更新或卸载本软件");
            return Err(LpmError::UnsupportedSystem {
                detail: "您的系统不受支持，请等待后续更新或卸载本软件".to_string(),
            });
        }
    }

    let backend = backend.unwrap_or(BackendKind::Zypper);
    let cfg = config::Config {
        config_version: 1,
        config: config::RuntimeConfig {
            os: if os_id.is_empty() {
                backend.name().to_string()
            } else {
                os_id
            },
            pac_man: Some(backend.name().to_string()),
            model: Some(profile.model),
            root: true,
        },
        recovery: config::RecoveryConfig::default(),
    };

    // 4.2 生成配置 → 临时文件 + chown root:root + chmod 0644 + 原子重命名
    config::save_atomic(&path, &cfg)?;
    out::info(format!(
        "已生成配置文件 {}（后端 {}）。",
        path.display(),
        backend.name()
    ));

    profile.distro_id = cfg.config.os.clone();
    profile.native_backend = Some(backend);
    profile.model = model_for(profile.distro_id.as_str());
    Ok(cfg)
}

/// §3.5 交互式手动选择后端（本版本白名单只有 zypper / pacman）
fn ask_backend_manual() -> Result<Option<(String, BackendKind)>> {
    out::info("系统未检测成功，请手动输入包管理器：");
    out::raw("  1) zypper   （openSUSE 系）");
    out::raw("  2) pacman   （Arch 系）");
    let ans = match lpm_core::confirm::read_line("请输入 (1/2): ")? {
        Some(a) => a,
        None => return Ok(None),
    };
    match ans.trim() {
        "1" | "zypper" => {
            // zypper 需二次选择变体
            out::raw("  a) opensuse-tumbleweed （滚动）");
            out::raw("  b) opensuse-leap        （固定）");
            let v = match lpm_core::confirm::read_line("请选择变体 (a/b): ")? {
                Some(a) => a,
                None => return Ok(None),
            };
            match v.trim() {
                "a" | "tumbleweed" => Ok(Some(("opensuse-tumbleweed".into(), BackendKind::Zypper))),
                "b" | "leap" => Ok(Some(("opensuse-leap".into(), BackendKind::Zypper))),
                _ => Ok(None),
            }
        }
        "2" | "pacman" => Ok(Some(("arch".into(), BackendKind::Pacman))),
        _ => Ok(None),
    }
}

/// 发行版 → MODEL
fn model_for(distro_id: &str) -> Model {
    match distro_id {
        "opensuse-tumbleweed" => Model::Rolling,
        "opensuse-leap" | "sles" => Model::Fixed,
        "arch" | "cachyos" | "endeavouros" | "manjaro" => Model::Rolling,
        _ => Model::Fixed,
    }
}

/// §3.4 / §7.1 多后端优先级链
///
/// `--backend` > `--choose`(强制交互) > `LPM_BACKEND` 环境变量 > 配置记忆 >
/// **`/etc/os-release` 映射** > 单后端自动 / 多后端 TTY 交互 > 报错
///
/// §7.1 特别要求：os-release 映射必须排在 `command -v` 探测之前，
/// 否则多包管理器共存时会被误导向别的后端。
fn resolve_backend(
    cli: &cli::Cli,
    cfg: Option<&config::Config>,
    profile: &SystemProfile,
) -> Result<BackendKind> {
    // ① --backend
    if let Some(name) = &cli.backend {
        let b = BackendKind::from_name(name).ok_or_else(|| {
            usage(
                format!("未知后端: {name}"),
                format!(
                    "本版本支持的后端: {}",
                    BackendKind::ALL
                        .iter()
                        .map(|b| b.name())
                        .collect::<Vec<_>>()
                        .join(" / ")
                ),
            )
        })?;
        ensure_available(b)?;
        return Ok(b);
    }

    // ② --choose（强制交互）
    if cli.choose {
        let candidates = lpm_core::detect::detect_backends();
        return choose_backend(&candidates, profile);
    }

    // ③ LPM_BACKEND 环境变量
    if let Ok(v) = std::env::var("LPM_BACKEND") {
        if !v.trim().is_empty() {
            let b = BackendKind::from_name(&v).ok_or_else(|| {
                usage(
                    format!("未知后端: {v}"),
                    "LPM_BACKEND 只接受 zypper / pacman。",
                )
            })?;
            ensure_available(b)?;
            return Ok(b);
        }
    }

    // ④ 配置文件记忆
    //
    // 配置里记录了发行版；若它不在本版本白名单 → 直接拒绝，
    // 绝不因为本机恰好装了别的后端就静默换过去（宪法二）。
    if let Some(os) = cfg.map(|c| c.config.os.as_str()).filter(|s| !s.is_empty()) {
        if !lpm_core::detect::is_supported_distro(os) {
            out::error("您的系统不受支持，请等待后续更新或卸载本软件");
            return Err(LpmError::UnsupportedSystem {
                detail: format!(
                    "您的系统不受支持，请等待后续更新或卸载本软件（配置记录的发行版为 {os}，\
                     本版本仅支持 openSUSE 系与 Arch 系）。"
                ),
            });
        }
    }
    if let Some(name) = cfg.and_then(|c| c.config.pac_man.as_deref()) {
        if let Some(b) = BackendKind::from_name(name) {
            ensure_available(b)?;
            return Ok(b);
        }
    }
    // 配置记忆了发行版但没记后端 → 按发行版家族推出后端（与 os-release 同一张表）
    if let Some(os) = cfg.map(|c| c.config.os.as_str()).filter(|s| !s.is_empty()) {
        if let Some(b) = lpm_core::detect::backend_for_distro_id(os) {
            if lpm_core::detect::backend_available(b) {
                out::debug(format!("按配置里的发行版 {os} 选中后端: {}", b.name()));
                return Ok(b);
            }
        }
    }

    // ⑤ /etc/os-release 映射（§7.1）
    //
    // §7.1 要求：在同时装了多个包管理器的机器上，必须优先 `/etc/os-release`，
    // 不能被 `command -v` 探测误导向别的后端 —— 所以这一层排在单/多后端探测之前。
    // 映射结果存放在 `os_release_backend`，不会被配置文件顶掉。
    if let Some(b) = profile.os_release_backend {
        if lpm_core::detect::backend_available(b) {
            out::debug(format!("按 /etc/os-release 映射选中后端: {}", b.name()));
            return Ok(b);
        }
        out::debug(format!(
            "/etc/os-release 映射到 {}，但本机不可用（缺二进制或状态目录），继续按探测裁决。",
            b.name()
        ));
    }

    // ⑥ 单后端自动 / 多后端 TTY 交互
    let candidates = lpm_core::detect::detect_backends();
    match candidates.len() {
        0 => {
            // 发行版不在白名单 → E_UNSUPPORTED_SYSTEM（而不是笼统的「后端不可用」）
            if !lpm_core::detect::is_supported_distro(&profile.distro_id) {
                out::error("您的系统不受支持，请等待后续更新或卸载本软件");
                return Err(LpmError::UnsupportedSystem {
                    detail: format!(
                        "您的系统不受支持，请等待后续更新或卸载本软件（当前 {}，本版本仅支持 openSUSE 系与 Arch 系）。",
                        if profile.distro_id.is_empty() {
                            "未识别的系统"
                        } else {
                            profile.distro_id.as_str()
                        }
                    ),
                });
            }
            Err(LpmError::Backend {
                msg: "未检测到可用的包管理器后端。".to_string(),
                hint: "本版本只实现 zypper (openSUSE 系) 与 pacman (Arch 系)；请确认后端已安装。"
                    .to_string(),
            })
        }
        1 => Ok(candidates[0]),
        _ => choose_backend(&candidates, profile),
    }
}

/// 后端可用性检查（§3.1：二进制存在 ≠ 后端可用）
fn ensure_available(b: BackendKind) -> Result<()> {
    if lpm_core::detect::backend_available(b) {
        return Ok(());
    }
    Err(LpmError::Backend {
        msg: format!("后端 {b} 不可用（缺少二进制或状态目录）。"),
        hint: format!(
            "需要 {} 与状态目录 {} 同时存在。",
            b.binary(),
            b.state_dir()
        ),
    })
}

/// §3.4 交互式后端选择菜单
fn choose_backend(candidates: &[BackendKind], profile: &SystemProfile) -> Result<BackendKind> {
    if candidates.is_empty() {
        return Err(LpmError::Backend {
            msg: "没有可选的后端。".to_string(),
            hint: "本版本只实现 zypper 与 pacman。".to_string(),
        });
    }
    if !lpm_core::term::stdin_is_tty() {
        // 非 TTY 多后端无默认 → 报错列候选，绝不挂起
        return Err(usage(
            format!(
                "--choose 需要交互选择后端，但当前不是终端（候选: {}）。",
                candidates
                    .iter()
                    .map(|b| b.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            "非交互环境请用 --backend <name> 明确指定。",
        ));
    }

    out::info("请选择包管理器后端：");
    for (i, b) in candidates.iter().enumerate() {
        let native = if profile.native_backend == Some(*b) {
            "  ← 系统原生后端"
        } else {
            ""
        };
        out::raw(format!("  {}) {}{}", i + 1, b.name(), native));
    }
    out::hint("输入数字选择；输入 !数字 可将其设为默认。");

    let ans = match lpm_core::confirm::read_line("请选择: ")? {
        Some(a) => a,
        None => return Err(usage("未选择后端。", "请用 --backend <name> 明确指定。")),
    };
    let ans = ans.trim();
    let (set_default, num) = match ans.strip_prefix('!') {
        Some(rest) => (true, rest),
        None => (false, ans),
    };
    let idx: usize = num.parse::<usize>().unwrap_or(0);
    if idx == 0 || idx > candidates.len() {
        return Err(usage(
            format!("无效选择: {ans}"),
            format!("请输入 1..={} 之间的数字。", candidates.len()),
        ));
    }
    let chosen = candidates[idx - 1];
    if set_default {
        persist_default(chosen);
    }
    Ok(chosen)
}

/// 把选择的后端记为默认（需要写 /etc/lpm.d/config.toml，非 root 会失败并如实告知）
fn persist_default(b: BackendKind) {
    let path = lpm_core::config_path();
    let mut cfg = match config::load(&path) {
        Ok(Some(c)) => c,
        _ => config::Config::default(),
    };
    cfg.config.pac_man = Some(b.name().to_string());
    match config::save_atomic(&path, &cfg) {
        Ok(()) => out::info(format!("已将 {b} 设为默认后端。")),
        Err(e) => out::warn(format!(
            "无法写入默认后端（{e}）；本次选择仅对本次运行有效。"
        )),
    }
}

/// §7.2 任务分发：Unix exec 交接参数 / stdio / 退出码
fn dispatch(ctx: &Ctx, module: &str, args: &[String]) -> Result<i32> {
    let path = lpm_core::lib_dir().join(module);
    if !path.is_file() {
        return Err(LpmError::ModuleMissing {
            module: module.to_string(),
            path: path.display().to_string(),
        });
    }
    out::debug(format!("exec: {} {}", path.display(), args.join(" ")));

    let mut cmd = Command::new(&path);
    cmd.args(args);
    for (k, v) in ctx.to_env() {
        cmd.env(k, v);
    }
    // exec 替换当前进程：stdio 与退出码天然直通
    // （exec 成功时不会返回，只有失败才返回 io::Error）
    let err = cmd.exec();
    Err(LpmError::Io {
        msg: format!("执行模块 {} 失败: {err}", path.display()),
    })
}
