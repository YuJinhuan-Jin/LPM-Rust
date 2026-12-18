//! §4 语义矩阵的后端实现
//!
//! 本版本（26.1）只实现两个后端：
//! - [`zypper`] —— openSUSE 系（Leap / Tumbleweed）
//! - [`pacman`] —— Arch 系（Arch / CachyOS / EndeavourOS / Manjaro）
//!
//! 后端只负责“把 lpm 动词翻译成原生调用”，**不翻译系统管理哲学**（宪法四）：
//! 交互、GPG、license、solver 一律留给后端自己。

pub mod pacman;
pub mod zypper;

#[cfg(test)]
mod tests;

use crate::ctx::Ctx;
use crate::detect::BackendKind;
use crate::error::LpmError;

/// §6.4 `be_exists` 三分支
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exists {
    /// 确实存在
    Yes,
    /// 确实不存在
    No,
    /// 查询出错（网络 / 锁 / 库异常）—— 绝不能误判为“不存在”
    Error,
}

/// §2.3 `lpm rol` 的命令级旗标
#[derive(Debug, Clone, Copy, Default)]
pub struct RollOpts {
    /// `-u` / `--update`：SUSE Leap 改好 repo 后执行 `zypper dup`
    pub update: bool,
    /// `--user`：仅更新 nix 用户 profile（nix 专属）
    pub user: bool,
    /// `--rebuild`：重建 NixOS 系统配置（nix 专属）
    pub rebuild: bool,
}

impl RollOpts {
    /// `--user` 与 `--rebuild` 互斥（§4.4：两旗标同给 → 硬错误）
    pub fn both_nix_flags(&self) -> bool {
        self.user && self.rebuild
    }
}

/// §6.1 rc=7 的等待重试策略
#[derive(Debug, Clone)]
pub struct LockRetry {
    /// 等待秒数
    pub delay_secs: u64,
    /// 提示文案
    pub message: String,
}

/// 后端契约
pub trait Backend {
    /// 后端种类
    fn kind(&self) -> BackendKind;

    /// 可执行程序名
    fn program(&self) -> &'static str;

    /// 后端专用环境变量（如 zypper 的 ZYPP_CURL2 / ZYPP_PCK_PRELOAD）
    fn envs(&self) -> Vec<(String, String)>;

    /// §4.1 install
    fn install_args(&self, ctx: &Ctx, pkgs: &[String]) -> Vec<String>;

    /// §4.1 remove
    fn remove_args(&self, ctx: &Ctx, pkgs: &[String]) -> Vec<String>;

    /// §4.2 up
    fn update_args(&self, ctx: &Ctx) -> Vec<String>;

    /// §4.2 rol
    fn rolling_args(&self, ctx: &Ctx, opts: &RollOpts) -> Vec<String>;

    /// §4.3 refresh
    fn refresh_args(&self, ctx: &Ctx) -> Vec<String>;

    /// §4.1 info
    fn info_args(&self, pkg: &str) -> Vec<String>;

    /// §4.1 search
    fn search_args(&self, keyword: &str) -> Vec<String>;

    /// §2.4 透传槽
    fn native_args(&self, args: &[String]) -> Vec<String>;

    /// §6.4 三分支存在性判定
    fn exists(&self, ctx: &Ctx, pkg: &str) -> Exists;

    /// 失败分类：退出码 + stderr → 统一语义
    fn classify(&self, ctx: &Ctx, rc: i32, stderr: &str) -> LpmError;

    /// §5.3 冲突处理菜单（后端可选实现）
    ///
    /// 返回 `Some` 表示已经处理完这次失败（重试成功 / 用户放弃）。
    /// `log` 透传给冲突重试里的后端调用，保证重试过程也留档。
    fn conflict_menu(
        &self,
        _ctx: &Ctx,
        _rc: i32,
        _stderr: &str,
        _cmd: &[String],
        _log: &mut Option<crate::logging::LogSession>,
    ) -> Option<crate::error::Result<()>> {
        None
    }

    /// §6.1 / §10.2 #10：某些退出码允许「提示占用 + 一次等待重试」。
    ///
    /// 返回 `None` 表示该退出码不做重试；返回 `Some` 时执行层会等待后重试**一次**，
    /// 仍失败就放弃 —— 绝不静默循环重试。
    fn lock_retry(&self, _rc: i32) -> Option<LockRetry> {
        None
    }
}

/// 按名字构造后端
pub fn backend_for(kind: BackendKind) -> Box<dyn Backend> {
    match kind {
        BackendKind::Zypper => Box::new(zypper::Zypper),
        BackendKind::Pacman => Box::new(pacman::Pacman),
    }
}
