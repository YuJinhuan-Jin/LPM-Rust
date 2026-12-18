//! §10.2 #13 搜索刷屏 → pipe 到 `${PAGER:-less}`

use crate::error::{LpmError, Result};
use std::io::Write;
use std::process::{Command, Stdio};

/// 把文本交给分页器显示
///
/// 分页器启动失败时**不能把文本丢掉**（§10.2 #13 的反面：失败必须显式），
/// 因此失败时回落到直接输出到 stdout。
pub fn page(text: &str) -> Result<()> {
    // 非 TTY：直接输出，不进分页器
    if !crate::term::stdout_is_tty() {
        return print_direct(text);
    }

    let pager = std::env::var("PAGER").unwrap_or_else(|_| "less".to_string());
    let mut parts = pager.split_whitespace();
    let program = parts.next().unwrap_or("less");
    let args: Vec<String> = parts.map(|s| s.to_string()).collect();

    let mut child = match Command::new(program)
        .args(&args)
        .stdin(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            // 回落：直接输出，绝不静默吞掉搜索结果
            crate::out::warn(format!("启动分页器 {program} 失败（{e}），改为直接输出。"));
            return print_direct(text);
        }
    };
    if let Some(stdin) = child.stdin.as_mut() {
        let _ = stdin.write_all(text.as_bytes());
        if !text.ends_with('\n') {
            let _ = stdin.write_all(b"\n");
        }
    }
    drop(child.stdin.take());
    let status = child.wait().map_err(|e| LpmError::Io {
        msg: format!("等待分页器退出失败: {e}"),
    })?;
    // 用户在 less 里按 q 退出 → 状态非零属正常，不作为错误
    let _ = status;
    Ok(())
}

/// 直接输出到 stdout
fn print_direct(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    if !text.ends_with('\n') {
        let _ = out.write_all(b"\n");
    }
    let _ = out.flush();
    Ok(())
}
