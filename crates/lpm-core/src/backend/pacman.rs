//! pacman 后端（Arch / CachyOS / EndeavourOS / Manjaro）
//!
//! 规格书依据：
//! - §4.1 install→`pacman -S` / remove→`pacman -R`（**不用 `-Rs`**）/ search→`pacman -Ss` / info→`pacman -Si`
//! - §4.2 up/rol 互斥（pacman 是滚动模型）：up 教育式拒绝→指路 `lpm rol`；rol → `pacman -Syu`
//! - §4.3 refresh → `pacman -Sy` + partial upgrade 强警告
//! - §5.2 pacman 不需要 expect PTY 桥（冲突即炸型，事后解析足够）
//! - §5.3 冲突分流：事后提取 stderr 冲突信息 → 美化 → 菜单
//!   ①放弃 ②卸载冲突包重试（二次确认 + 展示将删列表）③文件冲突引导 `--overwrite`（风险警告）
//! - §6.4 `be_exists` 三分支

use super::{Backend, Exists, RollOpts};
use crate::ctx::Ctx;
use crate::detect::BackendKind;
use crate::error::{backend_err, not_found, LpmError, Result};
use crate::exec::{clean_log, run_capture, run_foreground};
use crate::out;

pub struct Pacman;

/// §5.3 pacman 失败分类（pacman 所有错误都返回 1，只能靠 stderr 内容区分）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailKind {
    NotFound,
    Locked,
    Conflict,
    Error,
}

impl FailKind {
    fn detect(stderr: &str) -> FailKind {
        let s = stderr.to_lowercase();
        if s.contains("conflicts with")
            || s.contains("are in conflict")
            || s.contains("conflicting files")
            || s.contains("failed to commit transaction")
            || s.contains("breaks dependency")
            || s.contains("could not satisfy dependencies")
        {
            FailKind::Conflict
        } else if s.contains("target not found") || s.contains("was not found") {
            FailKind::NotFound
        } else if s.contains("unable to lock database") || s.contains("could not lock") {
            FailKind::Locked
        } else {
            FailKind::Error
        }
    }
}

impl Backend for Pacman {
    fn kind(&self) -> BackendKind {
        BackendKind::Pacman
    }

    fn program(&self) -> &'static str {
        "pacman"
    }

    fn envs(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// §4.1 install → `pacman -S X`
    ///
    /// `--dry-run` → `pacman -Sp X`：`-p/--print` 只打印 URI 不执行安装，
    /// 配合 sync 库可以给出**依赖可解性预览**（§2.2 dry-run 契约）。
    fn install_args(&self, ctx: &Ctx, pkgs: &[String]) -> Vec<String> {
        let mut args = vec![if ctx.dry_run { "-Sp" } else { "-S" }.to_string()];
        if ctx.yes {
            args.push("--noconfirm".to_string());
        }
        args.extend(pkgs.iter().cloned());
        args
    }

    /// §4.1 remove → `pacman -R X`
    ///
    /// 强制不用 `-Rns`：只删指定包本身，孤儿依赖留给将来的 `lpm clean`。
    fn remove_args(&self, ctx: &Ctx, pkgs: &[String]) -> Vec<String> {
        let mut args = vec![if ctx.dry_run { "-Rp" } else { "-R" }.to_string()];
        if ctx.yes {
            args.push("--noconfirm".to_string());
        }
        args.extend(pkgs.iter().cloned());
        args
    }

    /// §4.2 up：pacman 是滚动模型，本不该走到这里；保底给全量升级
    fn update_args(&self, ctx: &Ctx) -> Vec<String> {
        let mut args = vec!["-Syu".to_string()];
        if ctx.yes {
            args.push("--noconfirm".to_string());
        }
        args
    }

    /// §4.2 rol → `pacman -Syu`
    fn rolling_args(&self, ctx: &Ctx, _opts: &RollOpts) -> Vec<String> {
        let mut args = vec!["-Syu".to_string()];
        if ctx.dry_run {
            args.push("--print".to_string());
        }
        if ctx.yes {
            args.push("--noconfirm".to_string());
        }
        args
    }

    /// §4.3 refresh → `pacman -Sy`
    fn refresh_args(&self, ctx: &Ctx) -> Vec<String> {
        let mut args = vec!["-Sy".to_string()];
        if ctx.yes {
            args.push("--noconfirm".to_string());
        }
        args
    }

    /// §4.1 info → `pacman -Si X`
    fn info_args(&self, pkg: &str) -> Vec<String> {
        vec!["-Si".to_string(), pkg.to_string()]
    }

    /// §4.1 search → `pacman -Ss X`
    fn search_args(&self, keyword: &str) -> Vec<String> {
        vec!["-Ss".to_string(), keyword.to_string()]
    }

    /// §2.4 透传槽：原样转发
    fn native_args(&self, args: &[String]) -> Vec<String> {
        args.to_vec()
    }

    /// §6.4 三分支
    ///
    /// pacman 找不到包与其它错误都返回 1 → 必须看 stderr 内容区分，
    /// 绝不把查询出错判成「不存在」（附录 A #1）。
    fn exists(&self, _ctx: &Ctx, pkg: &str) -> Exists {
        // 同步库不可读 → 查询必然出错，不能判成「不存在」
        if !std::path::Path::new("/var/lib/pacman/sync").is_dir() {
            return Exists::Error;
        }
        let args = vec!["-Si".to_string(), pkg.to_string()];
        match run_capture(self.program(), &args, &self.envs()) {
            Ok(o) if o.rc == 0 => Exists::Yes,
            Ok(o) => {
                let cleaned = clean_log(&o.stderr).to_lowercase();
                if cleaned.contains("was not found") || cleaned.contains("target not found") {
                    Exists::No
                } else {
                    Exists::Error
                }
            }
            Err(_) => Exists::Error,
        }
    }

    /// 失败分类
    fn classify(&self, _ctx: &Ctx, rc: i32, stderr: &str) -> LpmError {
        let cleaned = clean_log(stderr);
        match FailKind::detect(&cleaned) {
            FailKind::NotFound => not_found(
                "目标包不存在（pacman 找不到该包名）。",
                "请用 lpm se <关键字> 搜索正确包名（Arch 系包名与其它发行版不同，不做跨发行版映射）。",
            )
            .with_context(&cleaned),
            FailKind::Locked => backend_err(
                "pacman 数据库被锁（另一个 pacman 实例正在运行）。",
                "请关闭占用进程后重试。",
            )
            .with_context(&cleaned),
            FailKind::Conflict => backend_err(
                format!("pacman 事务失败：检测到冲突（退出码 {rc}）。"),
                "冲突选项见下方菜单；也可直接用 lpm native 重放原始命令。",
            )
            .with_context(&cleaned),
            FailKind::Error => backend_err(
                format!("pacman 执行失败（退出码 {rc}）。"),
                "用 lpm native 查看原始输出，或直接运行等价原生命令定位问题。",
            )
            .with_context(&cleaned),
        }
    }

    /// §5.3 冲突处理菜单
    fn conflict_menu(
        &self,
        ctx: &Ctx,
        _rc: i32,
        stderr: &str,
        cmd: &[String],
        log: &mut Option<crate::logging::LogSession>,
    ) -> Option<Result<()>> {
        let cleaned = clean_log(stderr);
        if FailKind::detect(&cleaned) != FailKind::Conflict {
            return None;
        }

        out::error("pacman 事务失败：检测到冲突（pacman 冲突即炸，没有 solver 菜单）。");
        print_conflict_detail(&cleaned);

        if !crate::term::stdin_is_tty() {
            out::hint("非交互环境：不提供冲突处理菜单，请手动处理后重试。");
            return Some(Err(backend_err(
                "pacman 事务因冲突失败。",
                "非交互环境不提供冲突菜单；请手动处理冲突后重试。",
            )));
        }

        out::raw("");
        out::raw("  1) 放弃（推荐）");
        out::raw("  2) 卸载冲突包后重试（pacman -R）");
        out::raw("  3) 文件冲突 → 引导 --overwrite（高风险）");
        let choice = match crate::confirm::read_line("请选择 (1/2/3, 默认 1): ") {
            Ok(Some(c)) => c,
            _ => {
                out::info("已取消。");
                return Some(Err(backend_err(
                    "pacman 事务因冲突失败。",
                    "用户取消了冲突处理菜单。",
                )));
            }
        };

        match choice.trim() {
            "2" => Some(self.retry_after_remove(ctx, &cleaned, cmd, log)),
            "3" => Some(self.retry_overwrite(ctx, cmd, log)),
            _ => {
                out::info("已放弃。");
                Some(Err(backend_err(
                    "pacman 事务因冲突失败。",
                    "用户选择了放弃（选项 1）。",
                )))
            }
        }
    }
}

impl Pacman {
    /// §5.3 选项②：展示将删列表 → 二次确认 → `pacman -R` → 重试原命令
    fn retry_after_remove(
        &self,
        ctx: &Ctx,
        stderr: &str,
        cmd: &[String],
        log: &mut Option<crate::logging::LogSession>,
    ) -> Result<()> {
        let victims = extract_conflicting_pkgs(stderr);
        if victims.is_empty() {
            return Err(backend_err(
                "未能从 pacman 输出中解析出冲突包名，无法自动卸载重试。",
                "请手动处理后重试。",
            ));
        }

        out::warn("将卸载以下冲突包（只删这些包本身，孤儿依赖留给将来的 lpm clean）:");
        for v in &victims {
            out::raw(format!("    - {v}"));
        }
        if !crate::confirm::confirm(
            format!("确认卸载上述 {} 个包并重试原操作？", victims.len()),
            ctx.yes,
        )? {
            out::info("已取消。");
            return Err(backend_err(
                "pacman 事务因冲突失败。",
                "用户取消了解除冲突包的操作。",
            ));
        }

        let mut rm: Vec<String> = vec!["-R".to_string()];
        rm.extend(victims.iter().cloned());
        let outcome = run_foreground(self.program(), &rm, &self.envs(), log)?;
        if outcome.rc != 0 {
            return Err(backend_err(
                format!("卸载冲突包失败（退出码 {}），已中止重试。", outcome.rc),
                "请手动处理冲突后重试。",
            ));
        }

        out::info("冲突包已卸载，重试原操作...");
        let outcome = run_foreground(self.program(), cmd, &self.envs(), log)?;
        if outcome.rc == 0 {
            Ok(())
        } else {
            Err(self.classify(ctx, outcome.rc, &outcome.stderr))
        }
    }

    /// §5.3 选项③：文件冲突 → 风险警告 → 引导 `--overwrite`
    fn retry_overwrite(
        &self,
        ctx: &Ctx,
        cmd: &[String],
        log: &mut Option<crate::logging::LogSession>,
    ) -> Result<()> {
        out::warn("文件冲突强制覆盖（--overwrite '*'）会直接覆盖系统上已存在的文件，");
        out::warn("可能导致系统不可恢复损坏。请仅在确认冲突文件确属无害时使用。");
        out::hint(format!(
            "等价原生命令: pacman --overwrite '*' {}",
            cmd.join(" ")
        ));
        if !crate::confirm::confirm("确认以 --overwrite '*' 重试？", ctx.yes)? {
            out::info("已取消。");
            return Err(backend_err(
                "pacman 事务因冲突失败。",
                "用户取消了 --overwrite 重试。",
            ));
        }
        let mut newcmd: Vec<String> = vec!["--overwrite".to_string(), "*".to_string()];
        newcmd.extend(cmd.iter().cloned());
        let outcome = run_foreground(self.program(), &newcmd, &self.envs(), log)?;
        if outcome.rc == 0 {
            Ok(())
        } else {
            Err(self.classify(ctx, outcome.rc, &outcome.stderr))
        }
    }
}

/// §5.3：提取冲突相关行给人看（这是冲突提取，不是空结果判定）
fn print_conflict_detail(cleaned: &str) {
    let mut n = 0;
    for line in cleaned.lines() {
        let lower = line.to_lowercase();
        if !(lower.contains("conflict")
            || lower.contains("breaks dependency")
            || lower.contains("depends on")
            || lower.contains("required by")
            || lower.contains("failed to commit"))
        {
            continue;
        }
        out::raw_err(format!("    | {}", line.trim_end()));
        n += 1;
        if n >= 8 {
            break;
        }
    }
}

/// §5.3：从 pacman 输出里解析出冲突包名
fn extract_conflicting_pkgs(cleaned: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: String| {
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    };
    for line in cleaned.lines() {
        let line = line.trim();
        // `foo conflicts with package 'bar'`
        if let Some(idx) = line.find("conflicts with package") {
            if let Some(name) = quoted_after(line, idx) {
                push(name);
            }
        }
        // `'foo' and 'bar' are in conflict`
        if line.contains("are in conflict") {
            for name in all_quoted(line) {
                push(name);
            }
        }
        // `'foo' breaks dependency`
        if line.contains("breaks dependency") {
            for name in all_quoted(line) {
                push(name);
            }
        }
    }
    out
}

/// 取 `marker` 之后第一个引号里的内容
fn quoted_after(line: &str, from: usize) -> Option<String> {
    let rest = &line[from..];
    let start = rest.find('\'')?;
    let rest2 = &rest[start + 1..];
    let end = rest2.find('\'')?;
    Some(rest2[..end].to_string())
}

/// 取一行里所有单引号包裹的内容
fn all_quoted(line: &str) -> Vec<String> {
    let mut res = Vec::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\'' {
            let mut s = String::new();
            for c2 in chars.by_ref() {
                if c2 == '\'' {
                    break;
                }
                s.push(c2);
            }
            if !s.is_empty() {
                res.push(s);
            }
        }
    }
    res
}

/// 把 stderr 上下文挂到错误上（§5.1 层3 事后解析）
pub(crate) trait WithContext {
    fn with_context(self, stderr: &str) -> LpmError;
}

impl WithContext for LpmError {
    fn with_context(self, stderr: &str) -> LpmError {
        let cleaned = stderr.trim();
        if cleaned.is_empty() {
            return self;
        }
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
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_conflict_kind() {
        let s = "error: foo conflicts with bar (1.0-1)";
        assert_eq!(FailKind::detect(s), FailKind::Conflict);
    }

    #[test]
    fn detects_not_found_kind() {
        let s = "error: target not found: nosuchpkg";
        assert_eq!(FailKind::detect(s), FailKind::NotFound);
    }

    #[test]
    fn detects_locked_kind() {
        let s = "error: failed to init transaction (unable to lock database)";
        assert_eq!(FailKind::detect(s), FailKind::Locked);
    }

    #[test]
    fn extracts_conflicting_package_names() {
        let s = "error: 'foo' and 'bar' are in conflict\nerror: foo conflicts with package 'baz'";
        let v = extract_conflicting_pkgs(s);
        assert!(v.contains(&"foo".to_string()));
        assert!(v.contains(&"bar".to_string()));
        assert!(v.contains(&"baz".to_string()));
    }
}
