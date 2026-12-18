//! zypper 后端（openSUSE Leap / Tumbleweed）
//!
//! 规格书依据：
//! - §4.1 install→`zypper in` / remove→`zypper rm -R` / search→`zypper se` / info→`zypper info`
//! - §4.2 up/rol 互斥（MODEL=fixed 的 Leap：up=`zypper up`，rol 拒绝→指路 `lpm up`；
//!   MODEL=rolling 的 Tumbleweed：up 拒绝→指路 `lpm rol`，rol=`zypper dup`）
//! - §4.3 refresh → `zypper ref`
//! - §5.1 层1 前台直 exec；层3 事后解析
//! - §5.3 zypper 冲突分流：solver 菜单让它自己弹，lpm 事后按退出码补充说明
//! - §6.1 zypper rc 语义表
//! - §6.4 `be_exists` 三分支（必须 `--no-refresh`）

use super::{Backend, Exists, RollOpts};
use crate::ctx::Ctx;
use crate::detect::BackendKind;
use crate::error::{backend_err, not_found, LpmError};
use crate::exec::{clean_log, run_capture};
use crate::out;

/// §3：ZYPP_CURL2=1（curl2 新版已默认）/ ZYPP_PCK_PRELOAD=1（真提速）
const ZYPP_ENV: [(&str, &str); 2] = [("ZYPP_CURL2", "1"), ("ZYPP_PCK_PRELOAD", "1")];

pub struct Zypper;

impl Zypper {
    /// §3.2 openSUSE 变体
    pub fn variant(distro_id: &str) -> &'static str {
        match distro_id {
            "opensuse-tumbleweed" => "tumbleweed",
            "opensuse-leap" => "leap",
            id if id.starts_with("opensuse-leap") => "leap",
            id if id.starts_with("sles") => "sles",
            _ => "unknown",
        }
    }
}

impl Backend for Zypper {
    fn kind(&self) -> BackendKind {
        BackendKind::Zypper
    }

    fn program(&self) -> &'static str {
        "zypper"
    }

    fn envs(&self) -> Vec<(String, String)> {
        ZYPP_ENV
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// §4.1 install → `zypper in X`；`--dry-run` → `zypper in --dry-run X`
    fn install_args(&self, ctx: &Ctx, pkgs: &[String]) -> Vec<String> {
        let mut args = vec!["in".to_string()];
        if ctx.dry_run {
            args.push("--dry-run".to_string());
        }
        // §3.2 / §7.4：--yes 直接映射为后端非交互参数
        if ctx.yes {
            args.push("-y".to_string());
        }
        args.extend(pkgs.iter().cloned());
        args
    }

    /// §4.1 remove → `zypper rm -R X`
    ///
    /// ⚠️ 必须带 `-R`（`--no-force-resolution`）：zypper rm 默认 force-resolution
    /// 会连带删除依赖断裂的包，而 lpm 承诺“只删指定包”——不补 `-R` 就是空头支票。
    fn remove_args(&self, ctx: &Ctx, pkgs: &[String]) -> Vec<String> {
        let mut args = vec!["rm".to_string(), "-R".to_string()];
        if ctx.dry_run {
            args.push("--dry-run".to_string());
        }
        if ctx.yes {
            args.push("-y".to_string());
        }
        args.extend(pkgs.iter().cloned());
        args
    }

    /// §4.2 up → `zypper up`（仅 fixed 模型可用）
    fn update_args(&self, ctx: &Ctx) -> Vec<String> {
        let mut args = vec!["up".to_string()];
        if ctx.dry_run {
            args.push("--dry-run".to_string());
        }
        if ctx.yes {
            args.push("-y".to_string());
        }
        args
    }

    /// §4.2 rol → `zypper dup`（rolling 模型；Leap 用 `rol -u` 显式触发）
    fn rolling_args(&self, ctx: &Ctx, _opts: &RollOpts) -> Vec<String> {
        let mut args = vec!["dup".to_string()];
        if ctx.dry_run {
            args.push("--dry-run".to_string());
        }
        if ctx.yes {
            args.push("-y".to_string());
        }
        args
    }

    /// §4.3 refresh → `zypper ref`
    ///
    /// 注意：zypper 的 `ref` **不接受** `--dry-run`（该旗标只对
    /// in/rm/up/dup 等事务类命令有效），所以这里不加。
    fn refresh_args(&self, ctx: &Ctx) -> Vec<String> {
        let mut args = vec!["ref".to_string()];
        if ctx.yes {
            args.push("-y".to_string());
        }
        args
    }

    /// §4.1 info → `zypper info X`
    fn info_args(&self, pkg: &str) -> Vec<String> {
        vec!["info".to_string(), pkg.to_string()]
    }

    /// §4.1 search → `zypper se X`
    fn search_args(&self, keyword: &str) -> Vec<String> {
        vec!["se".to_string(), keyword.to_string()]
    }

    /// §2.4 透传槽：原样转发
    fn native_args(&self, args: &[String]) -> Vec<String> {
        args.to_vec()
    }

    /// §6.4 三分支：0 = 存在 / 104 = 确实不存在 / 其它 = 查询出错
    fn exists(&self, _ctx: &Ctx, pkg: &str) -> Exists {
        let args = vec![
            "--no-refresh".to_string(),
            "info".to_string(),
            pkg.to_string(),
        ];
        match run_capture(self.program(), &args, &self.envs()) {
            Ok(o) => match o.rc {
                0 => Exists::Yes,
                104 => Exists::No,
                _ => Exists::Error,
            },
            Err(_) => Exists::Error,
        }
    }

    /// §6.1 rc=7：ZYPP 被锁（PackageKit / 另一个 zypper 实例）
    ///
    /// 提示占用 + 一次等待重试机会再放弃，绝不静默循环重试。
    fn lock_retry(&self, rc: i32) -> Option<super::LockRetry> {
        if rc != 7 {
            return None;
        }
        Some(super::LockRetry {
            delay_secs: 5,
            message: "ZYPP 被锁（通常是 PackageKit 或另一个 zypper 实例在跑）。\
                      等待 5 秒后重试一次；若仍被占用，请关闭占用方后手动重试。"
                .to_string(),
        })
    }

    /// §6.1 zypper rc → 语义映射
    fn classify(&self, _ctx: &Ctx, rc: i32, stderr: &str) -> LpmError {
        let cleaned = clean_log(stderr);
        match rc {
            0 => backend_err(
                "zypper 返回了成功状态，但调用方仍进入了失败分支。",
                "请用 lpm native 重放原始命令定位问题。",
            ),
            4 => backend_err(
                "ZYPP 库错误（网络不可达/仓库异常），操作未完成。",
                "请检查网络与仓库可达性后重试；这不是「包不存在」。",
            ),
            5 => backend_err(
                "权限不足：本次操作需要管理员权限。",
                "请确认提权工具（run0/sudo）可用，或以 root 运行。",
            ),
            7 => backend_err(
                "ZYPP 被锁（通常是 PackageKit 或另一个 zypper 实例在跑）。",
                "关闭占用方（PackageKit / 另一 zypper）后重试。",
            ),
            104 => not_found(
                "包不存在：仓库中没有匹配的包。",
                "请用 lpm se <关键字> 搜索正确包名（不做跨发行版包名映射，请用目标发行版原生包名）。",
            ),
            105 => LpmError::Interrupted,
            106 => crate::error::LpmError::Partial {
                msg: "部分完成：仓库刷新失败被跳过，结果可能不完整。".to_string(),
                hint: "请执行 lpm ref 修复仓库元数据。".to_string(),
            },
            107 => backend_err(
                "基本成功，但 %post 安装脚本出错。",
                "请查看 /var/log/zypp/history 定位失败的脚本。",
            ),
            _ => backend_err(
                format!("zypper 执行失败（退出码 {rc}）。"),
                "用 lpm native 查看原始输出，或直接运行等价原生命令定位问题。",
            ),
        }
        .with_context(&cleaned)
    }
}

/// 把 stderr 上下文挂到错误上（§5.1 层3 事后解析）
trait WithContext {
    fn with_context(self, stderr: &str) -> LpmError;
}

impl WithContext for LpmError {
    fn with_context(self, stderr: &str) -> LpmError {
        let cleaned = stderr.trim();
        if cleaned.is_empty() {
            return self;
        }
        // 只展示前 8 行，避免刷屏
        let snippet: Vec<&str> = cleaned.lines().take(8).collect();
        let detail = snippet.join("\n    | ");
        match self {
            LpmError::Backend { msg, hint } => LpmError::Backend {
                msg: format!("{msg}\n    | {detail}"),
                hint,
            },
            LpmError::NotFound { msg, hint } => LpmError::NotFound {
                msg: format!("{msg}\n    | {detail}"),
                hint,
            },
            LpmError::Partial { msg, hint } => LpmError::Partial {
                msg: format!("{msg}\n    | {detail}"),
                hint,
            },
            other => other,
        }
    }
}

/// 打印 zypper 失败后的补充说明（§5.3：solver 菜单让它自己弹，lpm 只做事后补充）
pub fn report_extra(ctx: &Ctx, rc: i32) {
    if rc == 7 {
        out::hint("若占用方短时间内不会退出，可稍后重试；lpm 不会自动无限重试。");
    }
    if ctx.dry_run {
        out::info("本次为 --dry-run 预览：只保证依赖可解性预览，不保证文件冲突检测。");
    }
}
