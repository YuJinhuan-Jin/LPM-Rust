//! §2.1 核心动词的跨后端编排
//!
//! 三级火箭正交（§2.1）：
//! - `up`  同版本保守更新（fixed 模型）
//! - `rol` 同版本全量 / 滚动更新（rolling 模型）
//!
//! 语义互不重叠：up / rol 按 MODEL 互斥裁决。

use crate::backend::{backend_for, Backend, RollOpts};
use crate::ctx::Ctx;
use crate::detect::Model;
use crate::error::{usage, LpmError, Result};
use crate::exec::{run_capture, run_capture_logged, run_foreground};
use crate::logging::LogSession;
use crate::out;

/// 收尾日志并告知落盘位置
///
/// 日志是留痕，不是控制通道：写不进去也只提示，不影响操作结果。
fn close_log(log: Option<LogSession>, ok: bool) {
    if let Some(l) = log {
        let path = l.path().to_path_buf();
        l.finish();
        if ok {
            out::info(format!("日志已保存: {}", path.display()));
        } else {
            out::info(format!(
                "日志已保存（本次操作失败，详见日志）: {}",
                path.display()
            ));
        }
    }
}

/// 打印等价原生命令（宪法一：简化但不遮蔽）
fn show_native(backend: &dyn Backend, args: &[String]) {
    out::info(format!(
        "等价原生命令: {} {}",
        backend.program(),
        args.join(" ")
    ));
}

/// 层1 执行 + 层3 事后处理
fn run_mutating(
    ctx: &Ctx,
    backend: &dyn Backend,
    args: &[String],
    log: &mut Option<LogSession>,
) -> Result<()> {
    let mut outcome = run_foreground(backend.program(), args, &backend.envs(), log)?;

    // §6.1 / §10.2 #10：rc=7 之类「被占用」的退出码 → 提示 + 一次等待重试
    if outcome.rc != 0 {
        if let Some(retry) = backend.lock_retry(outcome.rc) {
            out::warn(&retry.message);
            out::info(format!("等待 {} 秒后重试一次…", retry.delay_secs));
            std::thread::sleep(std::time::Duration::from_secs(retry.delay_secs));
            outcome = run_foreground(backend.program(), args, &backend.envs(), log)?;
        }
    }

    if outcome.rc == 0 {
        return Ok(());
    }
    // §5.3 后端可选的冲突菜单
    if let Some(result) = backend.conflict_menu(ctx, outcome.rc, &outcome.stderr, args, log) {
        return result;
    }
    Err(backend.classify(ctx, outcome.rc, &outcome.stderr))
}

/// §2.1 install / in
pub fn install(ctx: &Ctx, pkgs: Vec<String>) -> Result<()> {
    if pkgs.is_empty() {
        return Err(usage(
            "软件包名不能为空。",
            "用法: lpm install <包名...>   （多包用空格分隔）",
        ));
    }
    let backend = backend_for(ctx.backend);
    let args = backend.install_args(ctx, &pkgs);
    show_native(backend.as_ref(), &args);

    if ctx.dry_run {
        out::info("--dry-run：只做依赖可解性预览，不保证文件冲突检测。");
    }

    let mut log = LogSession::start("install", ctx, &args.join(" "));
    let res = run_mutating(ctx, backend.as_ref(), &args, &mut log);
    close_log(log, res.is_ok());
    res
}

/// §2.1 remove / rm —— 只删指定包，不连带清理依赖
pub fn remove(ctx: &Ctx, pkgs: Vec<String>) -> Result<()> {
    if pkgs.is_empty() {
        return Err(usage(
            "软件包名不能为空。",
            "用法: lpm remove <包名...>   （多包用空格分隔）",
        ));
    }
    let backend = backend_for(ctx.backend);
    let args = backend.remove_args(ctx, &pkgs);
    show_native(backend.as_ref(), &args);
    for p in &pkgs {
        out::raw(format!("    - {p}"));
    }
    out::hint("只删除指定包本身；被依赖的孤儿包留给将来的 lpm clean（不连带清理依赖）。");

    if ctx.dry_run {
        out::info("--dry-run：只做依赖可解性预览，不保证文件冲突检测。");
    }

    let mut log = LogSession::start("remove", ctx, &args.join(" "));
    let res = run_mutating(ctx, backend.as_ref(), &args, &mut log);
    close_log(log, res.is_ok());
    res
}

/// §2.1 update-system / up —— 固定发行版同版本更新
pub fn update_system(ctx: &Ctx) -> Result<()> {
    let backend = backend_for(ctx.backend);
    if ctx.model() == Model::Rolling {
        // §4.2 拒绝模板：带指路 + 等价原生命令
        return Err(usage(
            format!(
                "当前系统 ({}) 是滚动发行版，不支持 up。",
                ctx.profile.display_name()
            ),
            format!(
                "请使用: lpm rol   （等价于 {}）",
                ctx.backend.native_rolling()
            ),
        ));
    }
    let args = backend.update_args(ctx);
    show_native(backend.as_ref(), &args);
    let mut log = LogSession::start("update-system", ctx, &args.join(" "));
    let res = run_mutating(ctx, backend.as_ref(), &args, &mut log);
    close_log(log, res.is_ok());
    res
}

/// §2.1 rolling / rol —— 滚动发行版同版本全量更新
pub fn rolling(ctx: &Ctx, opts: RollOpts) -> Result<()> {
    // §4.4 两旗标同给 → 硬错误
    if opts.both_nix_flags() {
        return Err(usage(
            "--user 与 --rebuild 互斥，不能同时使用。",
            "二者都是 nix 后端专属旗标，当前版本只实现 zypper 与 pacman。",
        ));
    }
    // §2.3 后端不认识的专属旗标 → 报错列出适用场景，不得静默忽略
    if opts.user || opts.rebuild {
        let flag = if opts.user { "--user" } else { "--rebuild" };
        return Err(usage(
            format!(
                "旗标 {flag} 仅适用于 nix 后端，当前后端是 {}。",
                ctx.backend
            ),
            "--user / --rebuild 是 nix 后端专属场景；nix 后端在 lpm-rs 26.1 尚未实现。",
        ));
    }

    let backend = backend_for(ctx.backend);
    let args: Vec<String> = match ctx.backend {
        crate::detect::BackendKind::Zypper => {
            if opts.update {
                // §2.3 Leap 改好 repo 后执行 zypper dup；Tumbleweed 下等价常规滚动更新
                out::info("-u/--update：执行 zypper dup（Leap 改源后使用；Tumbleweed 下等价常规滚动更新）。");
                backend.rolling_args(ctx, &opts)
            } else if ctx.model() == Model::Rolling {
                backend.rolling_args(ctx, &opts)
            } else {
                // Leap / SLES：固定发行版不提供 rol → 教育式拒绝指路 lpm up
                return Err(usage(
                    format!(
                        "当前系统 ({}) 是固定发行版，不提供 rol（滚动更新）。",
                        ctx.profile.display_name()
                    ),
                    format!(
                        "请使用: lpm up   （等价于 {}）；若已改好 repo 要做大版本跃迁，用 lpm rol -u",
                        ctx.backend.native_update()
                    ),
                ));
            }
        }
        crate::detect::BackendKind::Pacman => {
            if opts.update {
                out::info("-u/--update：Arch 系等价常规滚动更新（仅 SUSE Leap 需要显式指定）。");
            }
            backend.rolling_args(ctx, &opts)
        }
    };

    show_native(backend.as_ref(), &args);
    let mut log = LogSession::start("rolling", ctx, &args.join(" "));
    let res = run_mutating(ctx, backend.as_ref(), &args, &mut log);
    close_log(log, res.is_ok());
    res
}

/// §2.1 refresh / ref —— 刷新仓库元数据
pub fn refresh(ctx: &Ctx) -> Result<()> {
    let backend = backend_for(ctx.backend);
    let args = backend.refresh_args(ctx);
    show_native(backend.as_ref(), &args);

    match ctx.backend {
        crate::detect::BackendKind::Pacman => {
            // §4.3 pacman -Sy + 强警告
            out::warn("pacman -Sy 只刷新仓库数据库，不升级任何已安装软件包。");
            out::warn("在 Arch 系上单独刷新数据库会制造 partial upgrade 状态：");
            out::warn(
                "已安装包与仓库版本不一致时，后续安装/升级任意包都可能覆盖共享库，导致系统不可用。",
            );
            out::warn(format!(
                "刷新后请立即执行: lpm rol   （等价于 {}）",
                ctx.backend.native_rolling()
            ));
        }
        crate::detect::BackendKind::Zypper => {
            if ctx.dry_run {
                // zypper 的 ref 不接受 --dry-run；refresh 本身只刷新元数据，
                // 因此这里只展示等价命令，不执行。
                out::info(
                    "zypper ref 不支持 --dry-run（该旗标只对事务类命令有效）；\
                     refresh 本身只刷新仓库元数据，本次仅展示等价命令，不执行。",
                );
                return Ok(());
            }
        }
    }

    let mut log = LogSession::start("refresh", ctx, &args.join(" "));
    let res = run_mutating(ctx, backend.as_ref(), &args, &mut log);
    close_log(log, res.is_ok());
    res
}

/// §2.1 info / inf —— 查询软件包详情（层2 单向管道）
pub fn info(ctx: &Ctx, pkg: &str) -> Result<()> {
    if pkg.trim().is_empty() {
        return Err(usage("软件包名不能为空。", "用法: lpm info <包名>"));
    }
    let backend = backend_for(ctx.backend);
    let args = backend.info_args(pkg);
    show_native(backend.as_ref(), &args);
    // §4.1：info 不需要 root → 不写 /var/lpm/log 日志
    // （该目录要 root 才能写；给不需要 root 的操作写日志只会平白多一次权限失败）
    let outcome = run_capture(backend.program(), &args, &backend.envs())?;
    if !outcome.stdout.is_empty() {
        out::raw(outcome.stdout.trim_end());
    }
    if outcome.rc == 0 {
        return Ok(());
    }
    Err(backend.classify(ctx, outcome.rc, &outcome.stderr))
}

/// §2.1 search / se —— 搜索软件包（层2 单向管道 + 分页）
pub fn search(ctx: &Ctx, keyword: &str) -> Result<()> {
    if keyword.trim().is_empty() {
        return Err(usage("搜索关键字不能为空。", "用法: lpm search <关键字>"));
    }
    let backend = backend_for(ctx.backend);
    let args = backend.search_args(keyword);
    show_native(backend.as_ref(), &args);
    let mut log = LogSession::start("search", ctx, &args.join(" "));
    let outcome = run_capture_logged(backend.program(), &args, &backend.envs(), &mut log)?;
    // §7.6 空结果判定用退出码，禁 grep 人类文案
    if let Err(e) = crate::pager::page(&outcome.stdout) {
        out::warn(format!("分页显示失败（{e}），改为直接输出。"));
        out::raw(outcome.stdout.trim_end());
    }
    let ok = outcome.rc == 0;
    close_log(log, ok);
    if ok {
        return Ok(());
    }
    Err(backend.classify(ctx, outcome.rc, &outcome.stderr))
}

/// §2.4 透传槽：原样转发给当前后端原生包管理器
///
/// 逃生舱：不做任何语义翻译，也不做红旗拦截（用户明确要求转发）。
pub fn native(ctx: &Ctx, args: Vec<String>) -> Result<()> {
    if args.is_empty() {
        return Err(usage(
            "native 需要透传给后端的参数。",
            "用法: lpm native <args...>   例: lpm native ps",
        ));
    }
    let backend = backend_for(ctx.backend);
    let mut log = LogSession::start("native", ctx, &args.join(" "));
    let outcome = run_foreground(backend.program(), &args, &backend.envs(), &mut log)?;
    let ok = outcome.rc == 0;
    close_log(log, ok);
    if ok {
        return Ok(());
    }
    // 后端输出（含 stderr）已在执行时回显过，这里不重复打印
    Err(LpmError::NativeExit { rc: outcome.rc })
}
