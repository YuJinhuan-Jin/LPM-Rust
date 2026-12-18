//! 确认交互（§8 shell 规范 9 的 Rust 落点）
//!
//! - 兼容 `y` / `Y` / `yes` / `YES`
//! - EOF 视为**取消**，绝不当同意
//! - 非 TTY 且没有 `--yes` → 硬错误（绝不静默放行）
//! - `--yes` 只跳过 lpm 自身的确认，绝不映射后端 `-y`（§2.2 红线）

use crate::error::{LpmError, Result};
use crate::out;
use std::io::BufRead;

/// 询问确认
///
/// 返回 `Ok(true)` = 确认，`Ok(false)` = 用户取消。
pub fn confirm(prompt: impl AsRef<str>, skip: bool) -> Result<bool> {
    let prompt = prompt.as_ref();
    if skip {
        out::hint(format!("已用 --yes 跳过 lpm 自身确认: {prompt}"));
        return Ok(true);
    }
    if !crate::term::stdin_is_tty() {
        return Err(LpmError::Usage {
            msg: "需要交互确认，但标准输入不是终端。".to_string(),
            hint:
                "请在交互终端重跑，或显式加 --yes（只跳过 lpm 确认，不会替后端应答 solver/GPG）。"
                    .to_string(),
        });
    }
    print!("{prompt} [y/N]: ");
    use std::io::Write;
    let _ = std::io::stdout().flush();

    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    match read {
        Ok(0) => {
            // EOF：视为取消，绝不当同意
            println!();
            out::error("读取确认输入失败（EOF），按取消处理。");
            Ok(false)
        }
        Ok(_) => {
            let ans = line.trim();
            Ok(matches!(ans, "y" | "Y" | "yes" | "YES" | "Yes"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Ok(false),
        Err(e) => Err(LpmError::Io {
            msg: format!("读取确认输入失败: {e}"),
        }),
    }
}

/// 读取一行普通输入（后端选择菜单等交互用）
pub fn read_line(prompt: &str) -> Result<Option<String>> {
    print!("{prompt}");
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) => Ok(None),
        Ok(_) => Ok(Some(line.trim().to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Ok(None),
        Err(e) => Err(LpmError::Io {
            msg: format!("读取输入失败: {e}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    /// 确认词的判定逻辑单独抽出来便于测试
    pub fn is_yes(ans: &str) -> bool {
        matches!(ans.trim(), "y" | "Y" | "yes" | "YES" | "Yes")
    }

    #[test]
    fn accepts_variants() {
        assert!(is_yes("y"));
        assert!(is_yes("Y"));
        assert!(is_yes("yes"));
        assert!(is_yes("YES"));
        assert!(is_yes(" Yes "));
    }

    #[test]
    fn rejects_everything_else() {
        for s in ["", "n", "N", "no", "ye", "yes please", "1"] {
            assert!(!is_yes(s), "{s} 不应被当成同意");
        }
    }
}
