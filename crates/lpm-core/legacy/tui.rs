//! §7.2 内置保底 TUI
//!
//! 主线曾内置 TUI；现已从主线剥离，1.x 起由 extra-tui 扩展提供。
//! 本文件是剥离前的底稿（不参与编译）。
//!
//! 布局参照 Shell 版 TUI（`lpm/tui.sh`）：
//! ```text
//! <ASCII banner>
//!
//! lpm 26.1 —— Linux Packages Manager
//! 后端: zypper   系统: openSUSE Tumbleweed   模型: rolling
//!
//!   1. 安装软件包              (lpm install)
//!   ...
//!   q. 退出
//!
//! 请选择操作 (1-9/q):
//! ```
//!
//! 交互约定（本次改版）：
//! - **所有输入都在备用屏幕内完成**：选完菜单项就地弹出输入框
//!   （`请输入软件包名称：`），不再「退出 TUI → 普通屏幕输入 → 再回到 TUI」；
//! - **所有执行都留在备用屏幕内**：后端输出直接落在 TUI 里（固定版本更新 /
//!   滚动更新 / 刷新软件包同样如此），执行完再回菜单；
//! - 输入逐字节读：Rust 的 `Stdin` 内部缓冲会把用户「提前敲好」的下一行
//!   截留在父进程，导致随后读 stdin 的子模块永远等不到输入。
//!
//! 规范落点：
//! - §2.5：非 root 启动时禁用需 root 的功能，并提供提权入口
//! - §8 规范 10：banner 宽度不够时降级纯文本（ASCII 画 122 列，窄终端必须降级）
//! - §8 规范 11：每轮重绘清屏；长输出走分页器
//! - §5.2 / §10.1 #6：TUI 内执行动作一律降级直 exec，不走 expect PTY 桥
//! - 附录 A #2/#3：read 带 EOF 保护，任何退出路径都恢复终端

use crate::ctx::Ctx;
use crate::out;
use crate::term::{self, TerminalGuard};
use std::io::Write;

/// ASCII banner（122 列宽）
const BANNER: [&str; 6] = [
    "██████╗  █████╗  ██████╗██╗  ██╗ █████╗  ██████╗ ███████╗    ███╗   ███╗ █████╗ ███╗   ██╗ █████╗  ██████╗ ███████╗██████╗",
    "██╔══██╗██╔══██╗██╔════╝██║ ██╔╝██╔══██╗██╔════╝ ██╔════╝    ████╗ ████║██╔══██╗████╗  ██║██╔══██╗██╔════╝ ██╔════╝██╔══██╗",
    "██████╔╝███████║██║     █████╔╝ ███████║██║  ███╗█████╗      ██╔████╔██║███████║██╔██╗ ██║███████║██║  ███╗█████╗  ██████╔╝",
    "██╔═══╝ ██╔══██║██║     ██╔═██╗ ██╔══██║██║   ██║██╔══╝      ██║╚██╔╝██║██╔══██║██║╚██╗██║██╔══██║██║   ██║██╔══╝  ██╔══██╗",
    "██║     ██║  ██║╚██████╗██║  ██╗██║  ██║╚██████╔╝███████╗    ██║ ╚═╝ ██║██║  ██║██║ ╚████║██║  ██║╚██████╔╝███████╗██║  ██║",
    "╚═╝     ╚═╝  ╚═╝ ╚═════╝╚═╝  ╚═╝╚═╝  ╚═╝ ╚═════╝ ╚══════╝    ╚═╝     ╚═╝╚═╝  ╚═╝╚═╝  ╚═══╝╚═╝  ╚═╝ ╚═════╝ ╚══════╝╚═╝  ╚═╝",
];

/// banner 最小可用宽度（ASCII 画 122 列 + 缩进余量）
const BANNER_MIN_COLS: u16 = 124;
/// 单行信息区的最小宽度
const WIDE_MIN_COLS: u16 = 60;

/// 菜单项
struct Item {
    /// 显示文本
    label: &'static str,
    /// 对应的 CLI 等价命令（宽终端时括号里显示）
    hint: &'static str,
    /// 对应命令（None = 提权入口）
    command: Option<&'static str>,
    /// 是否需要 root
    needs_root: bool,
    /// 是否为提权入口
    elevate: bool,
    /// TUI 内输入框的提示文案（None = 该项不需要输入）
    prompt: Option<&'static str>,
    /// 输入是否按空白拆成多个参数（包名 / 透传参数）
    multi: bool,
}

const ITEMS: [Item; 9] = [
    Item {
        label: "安装软件包",
        hint: "lpm install",
        command: Some("install"),
        needs_root: true,
        elevate: false,
        prompt: Some("请输入软件包名称（空格分隔多包）："),
        multi: true,
    },
    Item {
        label: "卸载软件包",
        hint: "lpm remove",
        command: Some("remove"),
        needs_root: true,
        elevate: false,
        prompt: Some("请输入软件包名称（空格分隔多包）："),
        multi: true,
    },
    Item {
        label: "搜索软件包",
        hint: "lpm search",
        command: Some("search"),
        needs_root: true,
        elevate: false,
        prompt: Some("请输入搜索关键字："),
        multi: false,
    },
    Item {
        label: "查询软件包详情",
        hint: "lpm info",
        command: Some("info"),
        needs_root: false,
        elevate: false,
        prompt: Some("请输入软件包名称："),
        multi: false,
    },
    Item {
        label: "固定版本更新",
        hint: "lpm update-system",
        command: Some("update-system"),
        needs_root: true,
        elevate: false,
        prompt: None,
        multi: false,
    },
    Item {
        label: "滚动更新",
        hint: "lpm rolling",
        command: Some("rolling"),
        needs_root: true,
        elevate: false,
        prompt: None,
        multi: false,
    },
    Item {
        label: "刷新仓库元数据",
        hint: "lpm refresh",
        command: Some("refresh"),
        needs_root: true,
        elevate: false,
        prompt: None,
        multi: false,
    },
    Item {
        label: "原生透传",
        hint: "lpm native",
        command: Some("native"),
        needs_root: true,
        elevate: false,
        prompt: Some("请输入要透传给后端的原生命令（例如 ps）："),
        multi: true,
    },
    Item {
        label: "以 root 重新运行",
        hint: "sudo lpm tui",
        command: None,
        needs_root: true,
        elevate: true,
        prompt: None,
        multi: false,
    },
];

/// TUI 的产出
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TuiAction {
    /// 执行某个命令（参数由用户在 TUI 中输入）
    Run {
        command: &'static str,
        args: Vec<String>,
    },
    /// 提权重启
    Elevate,
    /// 退出
    Quit,
}

/// 运行 TUI
///
/// `runner` 负责真正执行动作（主程序把模块 ELF 跑起来），返回进程退出码。
/// TUI 只负责交互与呈现 —— §8.2 的「薄壳铁律」。
pub fn run<F>(ctx: &Ctx, mut runner: F) -> Result<TuiAction, crate::error::LpmError>
where
    F: FnMut(&'static str, &[String]) -> i32,
{
    let mut guard = match TerminalGuard::enter() {
        Some(g) => g,
        None => {
            // 非 TTY：优雅退出，不进入交互循环（附录 A #2：不许死循环）
            out::hint("标准输入不是终端，TUI 需要交互式终端。");
            out::hint("可改用 CLI: lpm --help");
            return Ok(TuiAction::Quit);
        }
    };

    let is_root = ctx.is_root();
    let result = menu_loop(ctx, is_root, &mut guard, &mut runner);
    // 退出前先恢复终端（cleanup 只做恢复，绝不 exit 0）
    guard.restore();
    result
}

fn menu_loop<F>(
    ctx: &Ctx,
    is_root: bool,
    guard: &mut TerminalGuard,
    runner: &mut F,
) -> Result<TuiAction, crate::error::LpmError>
where
    F: FnMut(&'static str, &[String]) -> i32,
{
    loop {
        // §8 规范 11：每轮重绘清屏
        guard.alt_screen();
        term::clear_screen();
        draw(ctx, is_root);

        print!("请选择操作 (1-{}/q): ", ITEMS.len());
        let _ = std::io::stdout().flush();

        let choice = match read_line()? {
            Some(c) => c,
            None => {
                // EOF：优雅退出（附录 A #2）
                println!();
                out::info("输入结束，退出 TUI。");
                return Ok(TuiAction::Quit);
            }
        };

        let trimmed = choice.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("q") {
            out::info("Exit TUI. Bye!");
            return Ok(TuiAction::Quit);
        }
        let idx: usize = match trimmed.parse() {
            Ok(n) => n,
            Err(_) => {
                out::error("无效输入，请重新选择。");
                continue;
            }
        };
        if idx == 0 || idx > ITEMS.len() {
            out::error("无效输入，请重新选择。");
            continue;
        }

        let item = &ITEMS[idx - 1];
        if item.elevate {
            return Ok(TuiAction::Elevate);
        }
        let Some(command) = item.command else {
            return Ok(TuiAction::Quit);
        };
        if item.needs_root && !is_root {
            // §2.5：非 root 禁用需 root 的功能
            out::hint("该操作需要管理员权限，请先以 root 重新运行 lpm tui。");
            continue;
        }

        // 需要输入的动作：就在备用屏幕里弹输入框（不再退出 TUI）
        let args = match collect_args(item) {
            Some(a) => a,
            None => {
                out::info("已取消。");
                continue;
            }
        };

        // 执行：留在备用屏幕内，后端输出直接落在 TUI 里
        term::clear_screen();
        draw_run_header(command, &args);
        let rc = runner(command, &args);
        draw_run_footer(rc);

        // 按回车继续（仍在备用屏幕内）
        println!();
        print!("按回车继续...");
        let _ = std::io::stdout().flush();
        if read_line()?.is_none() {
            out::info("输入结束，退出 TUI。");
            return Ok(TuiAction::Quit);
        }
    }
}

/// 绘制界面
fn draw(ctx: &Ctx, is_root: bool) {
    let cols = term::term_cols();

    // banner：宽度不够就降级纯文本（§8 规范 10）
    if cols >= BANNER_MIN_COLS {
        for l in BANNER {
            out::raw(l);
        }
        out::raw("");
    }

    if cols >= WIDE_MIN_COLS {
        out::raw(format!(
            "lpm {} —— Linux Packages Manager",
            crate::version()
        ));
        out::raw(format!(
            "后端: {}   系统: {}   模型: {}",
            ctx.backend,
            ctx.profile.display_name(),
            ctx.model().name()
        ));
    } else {
        // 窄终端：分行输出，避免折行错位
        out::raw(format!("lpm {}", crate::version()));
        out::raw("Linux Packages Manager");
        out::raw(format!("后端: {}", ctx.backend));
        out::raw(format!("系统: {}", ctx.profile.display_name()));
        out::raw(format!("模型: {}", ctx.model().name()));
    }
    if !is_root {
        out::raw("当前非 root：需 root 的功能已禁用，可用「以 root 重新运行」提权。");
    }
    out::raw("");

    let wide = cols >= WIDE_MIN_COLS;
    if wide {
        // CJK 是双宽字符 —— 按显示宽度对齐，不能用字符数
        let label_w = ITEMS
            .iter()
            .map(|i| display_width(i.label))
            .max()
            .unwrap_or(0)
            + 2;
        for (i, item) in ITEMS.iter().enumerate() {
            let disabled = if item.needs_root && !is_root && !item.elevate {
                "  (需要 root)"
            } else {
                ""
            };
            out::raw(format!(
                "  {:>2}. {}({}){disabled}",
                i + 1,
                pad_to(item.label, label_w),
                item.hint
            ));
        }
    } else {
        for (i, item) in ITEMS.iter().enumerate() {
            let disabled = if item.needs_root && !is_root && !item.elevate {
                "  (需要 root)"
            } else {
                ""
            };
            out::raw(format!("  {:>2}. {}{disabled}", i + 1, item.label));
        }
    }
    out::raw("   q. 退出");
    out::raw("");
}

/// 执行视图的标题栏
fn draw_run_header(command: &str, args: &[String]) {
    let mut line = format!("▶ 正在执行: lpm {command}");
    if !args.is_empty() {
        line.push(' ');
        line.push_str(&args.join(" "));
    }
    out::raw(line);
    out::raw(separator());
}

/// 执行视图的收尾栏
fn draw_run_footer(rc: i32) {
    out::raw(separator());
    let label = if rc == 0 { "成功" } else { "失败" };
    out::raw(format!("■ 退出码: {rc}（{label}）"));
}

/// 分隔线宽度（跟随终端宽度）
fn separator() -> String {
    let w = (term::term_cols() as usize).clamp(20, 78);
    "─".repeat(w)
}

/// 显示宽度（东亚宽字符按 2 列算）
fn display_width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let cp = c as u32;
            if (0x1100..=0x115F).contains(&cp)      // 谚文字母
                || (0x2E80..=0x303E).contains(&cp)  // CJK 部首与标点
                || (0x3041..=0x33FF).contains(&cp)  // 假名、兼容字符
                || (0x3400..=0x4DBF).contains(&cp)  // CJK 扩展 A
                || (0x4E00..=0x9FFF).contains(&cp)  // CJK 统一表意文字
                || (0xF900..=0xFAFF).contains(&cp)  // CJK 兼容表意文字
                || (0xFF00..=0xFF60).contains(&cp)  // 全角形式
                || (0xFFE0..=0xFFE6).contains(&cp)
            {
                2
            } else {
                1
            }
        })
        .sum()
}

/// 右侧补空格到指定显示宽度
fn pad_to(s: &str, width: usize) -> String {
    let w = display_width(s);
    let mut out = String::from(s);
    for _ in w..width {
        out.push(' ');
    }
    out
}

/// 输入框的内容宽度
fn input_box_width(cols: u16) -> usize {
    (cols as usize).saturating_sub(6).clamp(24, 64)
}

/// 在备用屏幕内收集参数（弹输入框）
///
/// 返回 `None` = 用户取消（空输入）。
fn collect_args(item: &Item) -> Option<Vec<String>> {
    let Some(prompt) = item.prompt else {
        // 不需要输入的动作（固定版本更新 / 滚动更新 / 刷新软件包）
        return Some(Vec::new());
    };

    let inner = input_box_width(term::term_cols());
    out::raw(format!("╭{}╮", "─".repeat(inner + 2)));
    out::raw(format!("│ {prompt}"));
    let _ = std::io::stdout().flush();

    let line = match read_line() {
        Ok(Some(l)) => l,
        _ => {
            // EOF：把框补齐再退出，免得界面缺一块
            println!();
            out::raw(format!("│{}│", " ".repeat(inner)));
            out::raw(format!("╰{}╯", "─".repeat(inner + 2)));
            return None;
        }
    };

    // 补齐输入框右边界（用户输入的内容已经由终端回显在提示后面）
    let used = display_width(&format!("{prompt}{line}"));
    let pad = inner.saturating_sub(used);
    out::raw(format!("{}│", " ".repeat(pad)));
    out::raw(format!("╰{}╯", "─".repeat(inner + 2)));

    if line.trim().is_empty() {
        return None;
    }
    if item.multi {
        Some(line.split_whitespace().map(|x| x.to_string()).collect())
    } else {
        Some(vec![line.trim().to_string()])
    }
}

/// 逐字节读一行（EOF 返回 None）
///
/// 不用 `stdin().read_line()`：Rust 的 `Stdin` 内部有共享缓冲，会把用户
/// 「提前敲好」的下一行截留在父进程里 —— 随后读 stdin 的子模块就永远等不到
/// 输入。逐字节读则把多余输入留在内核的 tty 缓冲里，子模块能接着读到。
fn read_line() -> Result<Option<String>, crate::error::LpmError> {
    let mut bytes: Vec<u8> = Vec::new();
    let mut buf = [0u8; 1];
    loop {
        // SAFETY: buf 是合法的 1 字节缓冲，STDIN_FILENO 有效
        let n = unsafe {
            libc::read(
                libc::STDIN_FILENO,
                buf.as_mut_ptr() as *mut libc::c_void,
                buf.len(),
            )
        };
        if n == 0 {
            // EOF
            return Ok(if bytes.is_empty() {
                None
            } else {
                Some(String::from_utf8_lossy(&bytes).to_string())
            });
        }
        if n < 0 {
            let err = std::io::Error::last_os_error();
            match err.kind() {
                std::io::ErrorKind::Interrupted => continue,
                std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    continue;
                }
                _ => {
                    return Err(crate::error::LpmError::Io {
                        msg: format!("读取输入失败: {err}"),
                    })
                }
            }
        }
        match buf[0] {
            b'\n' => return Ok(Some(String::from_utf8_lossy(&bytes).to_string())),
            b'\r' => continue,
            c => bytes.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_fits_declared_width() {
        // banner 声明 122 列，阈值必须留出余量
        let w = BANNER.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        assert!((122..=124).contains(&w), "banner 实际宽度 {w}");
        assert!(BANNER_MIN_COLS as usize >= w);
    }

    #[test]
    fn menu_has_our_own_options() {
        let labels: Vec<&str> = ITEMS.iter().map(|i| i.label).collect();
        assert_eq!(labels.len(), 9);
        assert!(labels.contains(&"安装软件包"));
        assert!(labels.contains(&"原生透传"));
        assert!(labels.contains(&"以 root 重新运行"));
    }

    #[test]
    fn display_width_counts_cjk_as_two_columns() {
        assert_eq!(display_width("abc"), 3);
        assert_eq!(display_width("安装软件包"), 10);
        assert_eq!(display_width("以 root 重新运行"), 16);
        // 补齐后显示宽度一致
        let w = display_width("查询软件包详情");
        assert_eq!(display_width(&pad_to("查询软件包详情", w)), w);
        assert_eq!(display_width(&pad_to("滚动更新", w)), w);
    }

    /// 安装 / 卸载 / 搜索 / 查询必须在 TUI 内有输入框
    #[test]
    fn package_operations_have_input_box() {
        for cmd in ["install", "remove", "search", "info"] {
            let item = ITEMS
                .iter()
                .find(|i| i.command == Some(cmd))
                .unwrap_or_else(|| panic!("{cmd} 菜单项缺失"));
            let prompt = item.prompt.unwrap_or_else(|| panic!("{cmd} 缺少输入框"));
            assert!(prompt.ends_with('：'), "提示应以全角冒号结尾: {prompt}");
            assert!(prompt.contains("请输入"), "提示文案异常: {prompt}");
        }
        assert!(ITEMS
            .iter()
            .find(|i| i.command == Some("info"))
            .unwrap()
            .prompt
            .unwrap()
            .contains("软件包名称"));
    }

    /// 固定版本更新 / 滚动更新 / 刷新不需要输入，直接执行
    #[test]
    fn update_operations_need_no_input() {
        for cmd in ["update-system", "rolling", "refresh"] {
            let item = ITEMS
                .iter()
                .find(|i| i.command == Some(cmd))
                .unwrap_or_else(|| panic!("{cmd} 菜单项缺失"));
            assert!(item.prompt.is_none(), "{cmd} 不应该有输入框");
        }
    }

    /// 多包输入按空白拆分，单值输入整体保留
    #[test]
    fn multi_flag_matches_command_semantics() {
        let install = ITEMS.iter().find(|i| i.command == Some("install")).unwrap();
        assert!(install.multi);
        let info = ITEMS.iter().find(|i| i.command == Some("info")).unwrap();
        assert!(!info.multi);
    }
}
