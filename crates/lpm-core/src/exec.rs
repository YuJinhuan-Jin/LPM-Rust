//! §5.1 三层执行模型
//!
//! | 层 | 场景 | 机制 |
//! |---|---|---|
//! | 层1 | 交互操作（install/remove/up/rol） | 前台直 exec，原生 UI 直接面对用户，零拦截 |
//! | 层2 | 查询操作（search/info/exists） | 单向管道 + 退出码判定 |
//! | 层3 | 失败后处理 | 事后解析 stderr/日志（进程已退出无死锁） |
//!
//! **禁止 coproc 双向管道**：isatty 检测管道导致 solver 菜单不出现；
//! sudo/GPG 读 `/dev/tty` 不走 stdin 会卡死；全双工转发缓冲满即死锁；
//! 退出码两层转发易丢。
//!
//! Rust 落点：
//! - 层1：`Command::status()` 继承 stdio（stdout 直通终端，stderr 落临时文件）
//! - 层2：`Command::output()` 单向捕获 + 退出码判定
//! - 层3：读临时文件里的 stderr 做分类与美化

use crate::error::{LpmError, Result};
use crate::logging::LogSession;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 一次执行的结局
#[derive(Debug, Clone)]
pub struct Outcome {
    /// 退出码
    pub rc: i32,
    /// stdout（层2 使用）
    pub stdout: String,
    /// stderr（层1/层3 使用）
    pub stderr: String,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        self.rc == 0
    }
}

/// 层1：前台执行（原生 UI 走 PTY，输出实时回显 + 留档）
///
/// 后端原生 UI（solver 菜单、GPG / license 提示）必须面对**真终端**，
/// 所以这一层不能把 stdout 换成普通管道 —— [`crate::pty`] 用伪终端解决：
/// 子进程看到的是 TTY，lpm 这一侧既能实时回显，也能把同一份输出写进日志。
///
/// `log` 为 `None` 时只是不留档，行为不变。
pub fn run_foreground(
    program: &str,
    args: &[String],
    envs: &[(String, String)],
    log: &mut Option<LogSession>,
) -> Result<Outcome> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }

    let (rows, cols) = crate::term::term_size();
    let outcome = match crate::pty::run(&mut cmd, cols, rows, |bytes| {
        // 实时回显：用户直接看到后端输出
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(bytes);
        let _ = out.flush();
        // 同时留档
        if let Some(l) = log.as_mut() {
            l.append_bytes(bytes);
        }
    }) {
        Ok(o) => o,
        Err(e) => {
            // PTY 不可用（受限容器 / 无 /dev/ptmx）→ 回退到直连执行。
            // 留档是附加价值，绝不能因为它挡住操作本身。
            crate::out::debug(format!("PTY 不可用（{e}），回退到直连执行"));
            return legacy_foreground(program, args, envs, log);
        }
    };

    if let Some(l) = log.as_mut() {
        l.note_rc(outcome.rc);
    }
    Ok(Outcome {
        rc: outcome.rc,
        stdout: String::new(),
        // PTY 把 stdout 与 stderr 合流了：失败摘要按合并后的输出给
        stderr: outcome.output,
    })
}

/// 层1 回退路径：没有 PTY 时直连执行（stdout 继承终端，stderr 落临时文件）
fn legacy_foreground(
    program: &str,
    args: &[String],
    envs: &[(String, String)],
    log: &mut Option<LogSession>,
) -> Result<Outcome> {
    let errfile = TempFile::new("lpm-stderr")?;
    let status = {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::from(std::fs::File::create(&errfile.path)?));
        for (k, v) in envs {
            cmd.env(k, v);
        }
        cmd.status().map_err(|e| LpmError::Io {
            msg: format!("执行 {program} 失败: {e}"),
        })?
    };
    let stderr = std::fs::read_to_string(&errfile.path).unwrap_or_default();
    // 后端的 stderr 一定要让用户看到（成功路径尤其重要：仓库警告、GPG 提示等
    // 在 rc=0 时也没有别的出口）。失败路径的摘要由调用方补充。
    if !stderr.trim().is_empty() {
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(stderr.as_bytes());
        let _ = err.flush();
        if let Some(l) = log.as_mut() {
            l.append(&stderr);
        }
    }
    let rc = status.code().unwrap_or(-1);
    if let Some(l) = log.as_mut() {
        l.note_rc(rc);
    }
    Ok(Outcome {
        rc,
        stdout: String::new(),
        stderr,
    })
}

/// 层2：单向管道捕获（查询类操作）
pub fn run_capture(program: &str, args: &[String], envs: &[(String, String)]) -> Result<Outcome> {
    let mut no_log: Option<LogSession> = None;
    capture_inner(program, args, envs, &mut no_log)
}

/// 层2 + 留档
pub fn run_capture_logged(
    program: &str,
    args: &[String],
    envs: &[(String, String)],
    log: &mut Option<LogSession>,
) -> Result<Outcome> {
    capture_inner(program, args, envs, log)
}

fn capture_inner(
    program: &str,
    args: &[String],
    envs: &[(String, String)],
    log: &mut Option<LogSession>,
) -> Result<Outcome> {
    let out = {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        cmd.output().map_err(|e| LpmError::Io {
            msg: format!("执行 {program} 失败: {e}"),
        })?
    };
    let outcome = Outcome {
        rc: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    };
    if let Some(l) = log.as_mut() {
        l.append(&outcome.stdout);
        l.append(&outcome.stderr);
        l.note_rc(outcome.rc);
    }
    Ok(outcome)
}

/// §5.2 坑2/坑3：去 CRLF（ONLCR → CRLF）+ 剥 ANSI 转义序列
pub fn clean_log(text: &str) -> String {
    let no_cr: String = text.chars().filter(|c| *c != '\r').collect();
    strip_ansi(&no_cr)
}

/// 剥 ANSI 转义序列（CSI / OSC）
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('[') => {
                // CSI: ESC [ 参数 中间字节 结束字节
                chars.next();
                while let Some(&c2) = chars.peek() {
                    chars.next();
                    if ('\x40'..='\x7e').contains(&c2) {
                        break;
                    }
                }
            }
            Some(']') => {
                // OSC: ESC ] ... BEL 或 ESC \
                chars.next();
                while let Some(c2) = chars.next() {
                    if c2 == '\x07' {
                        break;
                    }
                    if c2 == '\x1b' {
                        // ESC \ 结束
                        if chars.peek() == Some(&'\\') {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    out
}

/// 临时文件（§8 shell 规范 5：一律 mktemp + 登记清理，禁固定路径）
pub struct TempFile {
    pub path: PathBuf,
}

impl TempFile {
    /// 在 `TMPDIR`（默认 `/tmp`）下创建唯一临时文件
    pub fn new(prefix: &str) -> Result<TempFile> {
        let dir = std::env::var_os("TMPDIR")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        TempFile::in_dir(&dir, prefix)
    }

    /// 在**指定目录**下创建唯一临时文件
    ///
    /// §7.4 的「原子替换」要求临时文件与目标同处一个文件系统：
    /// `/tmp` 在多数发行版上是 tmpfs，跨设备 `rename` 会以 EXDEV 失败，
    /// 因此文件恢复场景必须把临时文件建在目标目录内。
    pub fn in_dir(dir: &Path, prefix: &str) -> Result<TempFile> {
        let pid = std::process::id();
        for attempt in 0..100u32 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0);
            let path = dir.join(format!(".{prefix}.{pid}.{nanos}.{attempt}.tmp"));
            match std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
            {
                Ok(_) => return Ok(TempFile { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(LpmError::Io {
                        msg: format!("创建临时文件 {} 失败: {e}", path.display()),
                    })
                }
            }
        }
        Err(LpmError::Io {
            msg: "创建临时文件失败：连续重试 100 次仍冲突".to_string(),
        })
    }

    pub fn read_to_string(&self) -> String {
        std::fs::read_to_string(&self.path).unwrap_or_default()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_cr() {
        let raw = "\x1b[1;31m错误\x1b[0m\r\n";
        assert_eq!(clean_log(raw), "错误\n");
    }

    #[test]
    fn temp_file_is_removed_on_drop() {
        let path = {
            let t = TempFile::new("lpm-test").unwrap();
            t.path.clone()
        };
        assert!(!path.exists());
    }
}
