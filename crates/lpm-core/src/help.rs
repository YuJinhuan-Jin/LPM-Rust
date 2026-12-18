//! §7.3 动态 HELP 与能力检测
//!
//! 运行时检测：
//! 1. 扫描 `/usr/lib/lpm-rs/` 核心模块
//! 2. 主线不含 `tui`（已剥离，1.x 起由 extra-tui 扩展提供）
//! 3. 模块缺失时在帮助里明确标注，不静默隐藏功能

use crate::ctx::Ctx;
use crate::detect::BackendKind;
use crate::manifest::CORE_MODULES;
use crate::out;

/// 命令定义
pub struct CommandDoc {
    /// 主命令名
    pub name: &'static str,
    /// 别名
    pub alias: Option<&'static str>,
    /// 说明
    pub desc: &'static str,
    /// §2.5 是否需要 root
    pub needs_root: bool,
    /// 对应的核心模块 ELF（None = 主程序内置）
    pub module: Option<&'static str>,
}

/// §2.1 核心动词表
pub const COMMANDS: [CommandDoc; 8] = [
    CommandDoc {
        name: "install",
        alias: Some("in"),
        desc: "安装软件包",
        needs_root: true,
        module: Some("lpm-install"),
    },
    CommandDoc {
        name: "remove",
        alias: Some("rm"),
        desc: "卸载软件包",
        needs_root: true,
        module: Some("lpm-remove"),
    },
    CommandDoc {
        name: "update-system",
        alias: Some("up"),
        desc: "固定发行版同版本更新",
        needs_root: true,
        module: Some("lpm-update-system"),
    },
    CommandDoc {
        name: "rolling",
        alias: Some("rol"),
        desc: "滚动发行版全量更新",
        needs_root: true,
        module: Some("lpm-rolling"),
    },
    CommandDoc {
        name: "refresh",
        alias: Some("ref"),
        desc: "刷新仓库元数据",
        needs_root: true,
        module: Some("lpm-refresh"),
    },
    CommandDoc {
        name: "info",
        alias: Some("inf"),
        desc: "查询软件包详情",
        needs_root: false,
        module: Some("lpm-info"),
    },
    CommandDoc {
        name: "search",
        alias: Some("se"),
        desc: "搜索软件包",
        needs_root: true,
        module: Some("lpm-search"),
    },
    CommandDoc {
        name: "native",
        alias: None,
        desc: "透传槽：原样转发给当前后端",
        needs_root: true,
        module: Some("lpm-native"),
    },
];

/// 渲染帮助
pub fn render_help(ctx: Option<&Ctx>) -> String {
    let lib_dir = ctx
        .map(|c| c.lib_dir.clone())
        .unwrap_or_else(crate::lib_dir);

    let mut s = String::new();
    s.push_str("lpm — Linux Packages Manager\n");
    s.push_str(&format!("{} {}\n\n", crate::PACKAGE_NAME, crate::version()));

    s.push_str("用法:\n");
    s.push_str(
        "  lpm [--backend <name>] [--choose|-c] [--dry-run] [--yes] <command> [args...]\n\n",
    );

    s.push_str("命令:\n");
    for cmd in COMMANDS {
        let mut label = cmd.name.to_string();
        if let Some(a) = cmd.alias {
            label.push_str(&format!(" | {a}"));
        }
        let mut line = format!("  {:<26}{}", label, cmd.desc);
        if cmd.needs_root {
            line.push_str("  [root]");
        }
        // 模块缺失时明确标注，不静默隐藏功能
        if let Some(m) = cmd.module {
            if !lib_dir.join(m).is_file() {
                line.push_str("  (模块缺失，1.x 起提供恢复工具)");
            }
        }
        s.push_str(&line);
        s.push('\n');
    }

    s.push_str("\n全局旗标:\n");
    s.push_str("  --backend <name>    强制指定后端（");
    s.push_str(
        &BackendKind::ALL
            .iter()
            .map(|b| b.name())
            .collect::<Vec<_>>()
            .join(" / "),
    );
    s.push_str("）\n");
    s.push_str("  -c, --choose        强制弹出后端选择菜单（与 --backend 互斥）\n");
    s.push_str("  --dry-run           只预览依赖可解性（不保证文件冲突检测）\n");
    s.push_str(
        "  --yes, -y           直接映射为后端非交互参数（zypper -y / pacman --noconfirm）\n",
    );
    s.push_str("  --color/--no-color  颜色输出控制\n");
    s.push_str("  --verbose           调试信息\n");
    s.push_str("  -h, --help          显示本帮助\n");
    s.push_str("      --help-codes    显示退出码与错误码\n");
    s.push_str("  -v, --version       显示版本信息\n");

    // 页脚彩蛋：放在帮助的最末尾（参照 APT 的「本 APT 具有超级牛力」）
    s.push_str("\n                               本LPM具有空指针神力\n");

    s
}

/// §6.2 / §6.3 退出码与错误码
pub fn render_help_codes() -> String {
    use crate::error::{code, exit};
    let mut s = String::new();
    s.push_str("lpm 对外退出码（§6.2）:\n");
    s.push_str(&format!("  {:<20}{:<6}{}\n", "EX_OK", exit::EX_OK, "成功"));
    s.push_str(&format!(
        "  {:<20}{:<6}{}\n",
        "EX_ERROR",
        exit::EX_ERROR,
        "一般错误"
    ));
    s.push_str(&format!(
        "  {:<20}{:<6}{}\n",
        "EX_USAGE",
        exit::EX_USAGE,
        "用法错误 / 互斥旗标 / 未知命令"
    ));
    s.push_str(&format!(
        "  {:<20}{:<6}{}\n",
        "EX_NOT_FOUND",
        exit::EX_NOT_FOUND,
        "包不存在"
    ));
    s.push_str(&format!(
        "  {:<20}{:<6}{}\n",
        "EX_PARTIAL",
        exit::EX_PARTIAL,
        "部分完成（仓库跳过等）"
    ));
    s.push_str(&format!(
        "  {:<20}{:<6}{}\n",
        "EX_INTERRUPTED",
        exit::EX_INTERRUPTED,
        "用户中断"
    ));

    s.push_str("\nlpm-rs 专属错误码（§6.3，独立区段 10..=13）:\n");
    s.push_str(&format!(
        "  {:<24}{:<6}{}\n",
        "E_ROOT_REQUIRED",
        code::E_ROOT_REQUIRED,
        "需 root 但当前非 root"
    ));
    s.push_str(&format!(
        "  {:<24}{:<6}{}\n",
        "E_MODULE_MISSING",
        code::E_MODULE_MISSING,
        "核心模块 ELF 缺失"
    ));
    s.push_str(&format!(
        "  {:<24}{:<6}{}\n",
        "E_NOT_IMPLEMENTED",
        code::E_NOT_IMPLEMENTED,
        "占位模块 / 功能未实现"
    ));
    s.push_str(&format!(
        "  {:<24}{:<6}{}\n",
        "E_UNSUPPORTED_SYSTEM",
        code::E_UNSUPPORTED_SYSTEM,
        "当前发行版不在白名单"
    ));
    s
}

/// §2.2 `--version`：实现、版本与 libc 目标
pub fn render_version(verbose: bool) -> String {
    let mut s = String::new();
    let triple = target_triple();
    s.push_str(&format!("{} {}\n", crate::PACKAGE_NAME, crate::version()));
    s.push_str(&format!(
        "implementation: {} (Rust, GNU libc target {triple})\n",
        crate::PACKAGE_NAME
    ));
    s.push_str(&format!("libc target: {triple}\n"));
    if verbose {
        s.push_str(&format!("build id: {}\n", crate::build_id()));
        s.push_str(&format!("build commit: {}\n", crate::BUILD_COMMIT));
        s.push_str(&format!("cargo version: {}\n", crate::VERSION_CARGO));
        s.push_str(&format!("lib dir: {}\n", crate::lib_dir().display()));
        s.push_str(&format!("config: {}\n", crate::config_path().display()));
        let (missing, present) = crate::manifest::scan_missing(&crate::lib_dir());
        s.push_str(&format!(
            "core modules: present={} missing={}\n",
            present.len(),
            missing.len()
        ));
        for m in &missing {
            s.push_str(&format!("  missing: {m}\n"));
        }
    }
    s
}

/// 目标三元组（跟随实际编译目标，不写死）
pub fn target_triple() -> &'static str {
    if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "aarch64", target_os = "linux")) {
        "aarch64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "x86_64", target_os = "freebsd")) {
        "x86_64-unknown-freebsd"
    } else {
        "unknown"
    }
}

/// 当前环境下可见的命令名
pub fn visible_command_names() -> Vec<&'static str> {
    COMMANDS.iter().map(|c| c.name).collect()
}

/// 打印帮助到 stdout
pub fn print_help(ctx: Option<&Ctx>) {
    out::raw(render_help(ctx).trim_end());
}

/// 打印退出码表
pub fn print_help_codes() {
    out::raw(render_help_codes().trim_end());
}

/// 按命令名或别名查找命令
pub fn lookup(name: impl AsRef<str>) -> Option<&'static CommandDoc> {
    let name = name.as_ref();
    COMMANDS
        .iter()
        .find(|c| c.name == name || c.alias.map(|a| a == name).unwrap_or(false))
}

/// 命令对应的模块 ELF 名
pub fn module_of(cmd: &CommandDoc) -> Option<&'static str> {
    cmd.module
}

/// 检查核心模块是否齐备
pub fn missing_core_modules(lib_dir: &std::path::Path) -> Vec<String> {
    let (missing, _) = crate::manifest::scan_missing(lib_dir);
    missing
}

/// 供 `--help` 使用：列出核心模块清单
pub fn core_module_list() -> Vec<&'static str> {
    CORE_MODULES.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 页脚彩蛋：位置参照 APT 的「本 APT 具有超级牛力」
    /// —— 在用法/命令块之后、选项段之前
    const FOOTER: &str = "本LPM具有空指针神力";

    #[test]
    fn help_contains_footer() {
        let h = render_help(None);
        assert!(h.contains(FOOTER), "帮助里应有页脚彩蛋");
    }

    #[test]
    fn footer_is_the_last_thing_in_help() {
        let h = render_help(None);
        let footer = h.find(FOOTER).expect("页脚存在");
        // 页脚之前要有实质内容（不是开头就甩彩蛋）
        assert!(h.find("命令:").expect("命令段存在") < footer);
        assert!(h.find("全局旗标:").expect("选项段存在") < footer);
        // 页脚之后只剩换行 —— 它必须在最末尾
        let rest = h[footer + FOOTER.len()..].trim();
        assert!(rest.is_empty(), "页脚之后不应还有内容: {rest:?}");
    }

    #[test]
    fn help_codes_have_no_footer() {
        // 退出码表是契约文档，不塞彩蛋
        assert!(!render_help_codes().contains(FOOTER));
    }

    #[test]
    fn help_skips_diagnostic_sections() {
        // 「后端 / 日志 / 扩展」是给排障看的诊断信息，普通用户不看 —— 不进帮助
        let h = render_help(None);
        for section in ["后端:", "日志:", "扩展:"] {
            assert!(!h.contains(section), "帮助里不应再出现「{section}」段");
        }
        // 核心内容必须在
        assert!(h.contains("命令:"));
        assert!(h.contains("全局旗标:"));
    }
}
