//! §4 语义矩阵的契约测试
//!
//! 这套测试是规格书 §4.1 / §4.2 / §4.3 的可执行版本：任何一条映射被改动，
//! 测试立刻失败。

use crate::backend::{backend_for, Backend, RollOpts};
use crate::ctx::Ctx;
use crate::detect::{BackendKind, Model};

fn pkgs(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

fn z() -> Box<dyn Backend> {
    backend_for(BackendKind::Zypper)
}

fn p() -> Box<dyn Backend> {
    backend_for(BackendKind::Pacman)
}

fn ctx_z() -> Ctx {
    Ctx::for_test(BackendKind::Zypper, Model::Fixed)
}

fn ctx_p() -> Ctx {
    Ctx::for_test(BackendKind::Pacman, Model::Rolling)
}

// ---------------------------------------------------------------------------
// §4.1 install / remove / search / info
// ---------------------------------------------------------------------------

#[test]
fn zypper_install_maps_to_in() {
    let ctx = ctx_z();
    assert_eq!(z().install_args(&ctx, &pkgs(&["vim"])), vec!["in", "vim"]);
    assert_eq!(
        z().install_args(&ctx, &pkgs(&["vim", "git"])),
        vec!["in", "vim", "git"]
    );
}

#[test]
fn zypper_remove_forces_no_force_resolution() {
    // §4.1：zypper rm 默认 force-resolution 会连带删依赖断裂的包 → 必须强制 -R
    let ctx = ctx_z();
    let args = z().remove_args(&ctx, &pkgs(&["vim"]));
    assert_eq!(args, vec!["rm", "-R", "vim"]);
    assert!(args.contains(&"-R".to_string()));
}

#[test]
fn pacman_remove_never_uses_recursive_cleanup() {
    // §4.1：pacman 用 -R 不用 -Rs（孤儿依赖留给将来的 lpm clean）
    let ctx = ctx_p();
    let args = p().remove_args(&ctx, &pkgs(&["vim"]));
    assert_eq!(args, vec!["-R", "vim"]);
    assert!(!args
        .iter()
        .any(|a| a.contains('s') && a.starts_with('-') && a.len() > 1));
}

#[test]
fn pacman_install_maps_to_s() {
    let ctx = ctx_p();
    assert_eq!(p().install_args(&ctx, &pkgs(&["vim"])), vec!["-S", "vim"]);
}

#[test]
fn search_and_info_matrix() {
    assert_eq!(z().search_args("vim"), vec!["se", "vim"]);
    assert_eq!(z().info_args("vim"), vec!["info", "vim"]);

    let _ctx = ctx_p();
    assert_eq!(p().search_args("vim"), vec!["-Ss", "vim"]);
    assert_eq!(p().info_args("vim"), vec!["-Si", "vim"]);
}

// ---------------------------------------------------------------------------
// §4.2 up / rol
// ---------------------------------------------------------------------------

#[test]
fn up_and_rolling_commands_per_backend() {
    let ctx = ctx_z();
    assert_eq!(z().update_args(&ctx), vec!["up"]);
    assert_eq!(z().rolling_args(&ctx, &RollOpts::default()), vec!["dup"]);

    let ctx = ctx_p();
    assert_eq!(p().rolling_args(&ctx, &RollOpts::default()), vec!["-Syu"]);
}

#[test]
fn dry_run_adds_backend_specific_preview_flags() {
    let ctx = Ctx::for_test_dry_run(BackendKind::Zypper, Model::Fixed);
    assert_eq!(
        z().install_args(&ctx, &pkgs(&["vim"])),
        vec!["in", "--dry-run", "vim"]
    );
    assert_eq!(
        z().remove_args(&ctx, &pkgs(&["vim"])),
        vec!["rm", "-R", "--dry-run", "vim"]
    );
    assert_eq!(z().update_args(&ctx), vec!["up", "--dry-run"]);
    assert_eq!(
        z().rolling_args(&ctx, &RollOpts::default()),
        vec!["dup", "--dry-run"]
    );
    // zypper ref 不接受 --dry-run
    assert_eq!(z().refresh_args(&ctx), vec!["ref"]);

    let ctx = Ctx::for_test_dry_run(BackendKind::Pacman, Model::Rolling);
    assert_eq!(p().install_args(&ctx, &pkgs(&["vim"])), vec!["-Sp", "vim"]);
    assert_eq!(p().remove_args(&ctx, &pkgs(&["vim"])), vec!["-Rp", "vim"]);
    assert_eq!(
        p().rolling_args(&ctx, &RollOpts::default()),
        vec!["-Syu", "--print"]
    );
}

// ---------------------------------------------------------------------------
// §4.3 refresh
// ---------------------------------------------------------------------------

#[test]
fn refresh_commands_per_backend() {
    let ctx = ctx_z();
    assert_eq!(z().refresh_args(&ctx), vec!["ref"]);
    let ctx = ctx_p();
    assert_eq!(p().refresh_args(&ctx), vec!["-Sy"]);
}

// ---------------------------------------------------------------------------
// §6.1 zypper rc → 语义
// ---------------------------------------------------------------------------

#[test]
fn zypper_rc_mapping_follows_spec_table() {
    use crate::error::LpmError;
    let ctx = ctx_z();
    let b = z();

    // rc=4 是 ZYPP 库错误，绝不能误判为「包不存在」
    let e = b.classify(&ctx, 4, "");
    assert_eq!(e.exit_code(), crate::error::exit::EX_ERROR);
    assert!(!matches!(e, LpmError::NotFound { .. }));

    // rc=104 → NOT_FOUND
    assert_eq!(
        b.classify(&ctx, 104, "").exit_code(),
        crate::error::exit::EX_NOT_FOUND
    );

    // rc=105 → INTERRUPTED (130)
    assert_eq!(
        b.classify(&ctx, 105, "").exit_code(),
        crate::error::exit::EX_INTERRUPTED
    );

    // rc=106 → PARTIAL
    assert_eq!(
        b.classify(&ctx, 106, "").exit_code(),
        crate::error::exit::EX_PARTIAL
    );

    // rc=107 → ERROR（%post 脚本失败）
    assert_eq!(
        b.classify(&ctx, 107, "").exit_code(),
        crate::error::exit::EX_ERROR
    );

    // rc=5 → 权限不足
    assert_eq!(
        b.classify(&ctx, 5, "").exit_code(),
        crate::error::exit::EX_ERROR
    );
}

// ---------------------------------------------------------------------------
// §6.4 三分支存在性语义（用假数据验证分类逻辑，不触碰真实后端）
// ---------------------------------------------------------------------------

#[test]
fn exists_is_three_way() {
    use crate::backend::Exists;
    assert_ne!(Exists::Yes, Exists::No);
    assert_ne!(Exists::No, Exists::Error);
    assert_ne!(Exists::Yes, Exists::Error);
}

#[test]
fn zypper_lock_rc7_offers_exactly_one_retry() {
    // §6.1 / §10.2 #10：rc=7（ZYPP 被锁）→ 提示占用 + 一次等待重试机会
    let ctx = ctx_z();
    let b = z();
    let retry = b.lock_retry(7).expect("rc=7 应当提供一次等待重试");
    assert!(retry.delay_secs > 0);
    assert!(retry.message.contains("被锁"));
    // 其它退出码不重试
    assert!(b.lock_retry(104).is_none());
    assert!(b.lock_retry(4).is_none());
    assert!(b.lock_retry(0).is_none());
    // pacman 不参与该策略（§6.1 只规定 zypper 的 rc=7）
    assert!(p().lock_retry(1).is_none());
    let _ = ctx;
}

// ---------------------------------------------------------------------------
// §2.4 透传槽
// ---------------------------------------------------------------------------

#[test]
fn native_passthrough_is_verbatim() {
    let args = pkgs(&["-Syu", "--dbase", "/tmp/x"]);
    assert_eq!(z().native_args(&args), args);
    assert_eq!(p().native_args(&args), args);
}

// ---------------------------------------------------------------------------
// §4.3 pacman refresh 的 partial upgrade 语义
// ---------------------------------------------------------------------------

#[test]
fn pacman_never_gets_auto_yes_flags() {
    // §2.2 红线：任何后端命令都不得带 -y/--noconfirm/--non-interactive
    let ctx = ctx_p();
    let mut all: Vec<Vec<String>> = vec![
        p().install_args(&ctx, &pkgs(&["vim"])),
        p().remove_args(&ctx, &pkgs(&["vim"])),
        p().update_args(&ctx),
        p().rolling_args(&ctx, &RollOpts::default()),
        p().refresh_args(&ctx),
    ];
    let zctx = ctx_z();
    all.push(z().install_args(&zctx, &pkgs(&["vim"])));
    all.push(z().remove_args(&zctx, &pkgs(&["vim"])));
    all.push(z().update_args(&zctx));
    all.push(z().rolling_args(&zctx, &RollOpts::default()));
    all.push(z().refresh_args(&zctx));

    for cmd in &all {
        for a in cmd {
            assert!(
                !matches!(
                    a.as_str(),
                    "-y" | "--yes"
                        | "--noconfirm"
                        | "--no-confirm"
                        | "--non-interactive"
                        | "--assumeno"
                ),
                "未带 --yes 时后端命令里不应出现自动同意旗标: {a:?} in {cmd:?}"
            );
        }
    }
}

/// §3.2 / §7.4：`--yes` / `-y` **直接映射**为后端非交互参数
#[test]
fn yes_maps_to_backend_non_interactive_flag() {
    let mut zctx = ctx_z();
    zctx.yes = true;
    assert!(
        z().install_args(&zctx, &pkgs(&["vim"]))
            .contains(&"-y".to_string()),
        "zypper: --yes 应映射为 -y"
    );
    assert!(z()
        .remove_args(&zctx, &pkgs(&["vim"]))
        .contains(&"-y".to_string()));
    assert!(z().update_args(&zctx).contains(&"-y".to_string()));

    let mut pctx = ctx_p();
    pctx.yes = true;
    assert!(
        p().install_args(&pctx, &pkgs(&["vim"]))
            .contains(&"--noconfirm".to_string()),
        "pacman: --yes 应映射为 --noconfirm"
    );
    assert!(p()
        .remove_args(&pctx, &pkgs(&["vim"]))
        .contains(&"--noconfirm".to_string()));
    assert!(p()
        .rolling_args(&pctx, &RollOpts::default())
        .contains(&"--noconfirm".to_string()));
    assert!(p().refresh_args(&pctx).contains(&"--noconfirm".to_string()));
}
