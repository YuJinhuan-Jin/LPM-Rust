//! PTY 桥：层1「前台直 exec」的落地细节
//!
//! 为什么要 PTY：
//! - 后端原生 UI（zypper 的 solver 菜单、pacman 的 `:: Proceed with installation?`）
//!   **必须**面对真终端，否则会退化成非交互模式；
//! - 但 lpm 又要把这一轮输出留档到 `/var/lpm/log/`（§2.1 操作留痕）。
//!
//! 做法与 `script(1)` 同构：
//! 1. `posix_openpt` 开一对伪终端，把真实终端的窗口尺寸复制过去；
//! 2. 子进程 `setsid()` + `TIOCSCTTY`，以 PTY 从端作为 0/1/2 与控制终端；
//! 3. 父进程读 PTY 主端 → 实时回显到自己的 stdout（用户看得见）+ 收集成日志；
//! 4. 父进程把自己的终端临时切到「弱 raw」（关回显 / 关规范模式 / 关 ISIG），
//!    把键盘输入转发给 PTY 主端 —— 子进程因此照样能收到交互输入；
//!    Ctrl-C 由 PTY 的行规程转成 SIGINT 送给子进程（父进程不吃这个信号）。
//!
//! 约束：
//! - 绝不用 `sh -c` 拼接命令（§7.2）；
//! - PTY 打开失败时回退到「直连执行」，绝不因为留档失败而挡住操作本身；
//! - 非 TTY 环境（脚本 / CI）不动终端模式，只做单向转发。

use crate::error::{LpmError, Result};
use std::os::unix::io::RawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

/// 一对伪终端
pub struct Pty {
    /// 主端（父进程读）
    master: RawFd,
    /// 从端（子进程用；父进程 spawn 后立刻关闭自己的副本）
    slave: Option<RawFd>,
}

/// PTY 运行的结局
#[derive(Debug, Clone, Default)]
pub struct PtyOutcome {
    /// 子进程退出码
    pub rc: i32,
    /// 收集到的输出（原始字节：含 `\r\n` 与 ANSI）
    pub output: String,
}

fn io_err(what: &str) -> LpmError {
    LpmError::Io {
        msg: format!("{what} 失败: {}", std::io::Error::last_os_error()),
    }
}

impl Pty {
    /// 打开一对伪终端，并把窗口尺寸设为 `cols` × `rows`
    pub fn open(cols: u16, rows: u16) -> Result<Pty> {
        // SAFETY: 全部是 POSIX 调用，返回值均已检查
        let master = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
        if master < 0 {
            return Err(io_err("posix_openpt"));
        }
        if unsafe { libc::grantpt(master) } != 0 {
            let e = io_err("grantpt");
            unsafe { libc::close(master) };
            return Err(e);
        }
        if unsafe { libc::unlockpt(master) } != 0 {
            let e = io_err("unlockpt");
            unsafe { libc::close(master) };
            return Err(e);
        }
        let mut name = [0 as libc::c_char; 128];
        if unsafe { libc::ptsname_r(master, name.as_mut_ptr(), name.len()) } != 0 {
            let e = io_err("ptsname_r");
            unsafe { libc::close(master) };
            return Err(e);
        }
        // SAFETY: name 以 NUL 结尾（ptsname_r 保证）
        let slave = unsafe {
            libc::open(
                name.as_ptr() as *const libc::c_char,
                libc::O_RDWR | libc::O_NOCTTY,
            )
        };
        if slave < 0 {
            let e = io_err("open(pty slave)");
            unsafe { libc::close(master) };
            return Err(e);
        }
        // 窗口尺寸必须与真实终端一致，否则后端 UI 会错位
        let ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: ws 尺寸合法，slave 是有效 fd
        unsafe {
            libc::ioctl(slave, libc::TIOCSWINSZ, &ws);
        }
        Ok(Pty {
            master,
            slave: Some(slave),
        })
    }

    /// 在 PTY 中启动命令
    ///
    /// 子进程成为新会话的首进程，PTY 从端是它的控制终端与 0/1/2。
    fn spawn(&self, cmd: &mut Command) -> Result<Child> {
        let slave = self.slave.unwrap_or(-1);
        // SAFETY: pre_exec 闭包只调用 async-signal-safe 的系统调用
        unsafe {
            cmd.pre_exec(move || {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(slave, libc::TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::dup2(slave, 0) < 0 || libc::dup2(slave, 1) < 0 || libc::dup2(slave, 2) < 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                if slave > 2 {
                    libc::close(slave);
                }
                Ok(())
            });
        }
        cmd.spawn().map_err(|e| LpmError::Io {
            msg: format!("启动子进程失败: {e}"),
        })
    }

    /// 父进程关闭从端副本（子进程退出后主端才会读到 EOF）
    fn close_slave(&mut self) {
        if let Some(fd) = self.slave.take() {
            // SAFETY: fd 有效且只关闭一次
            unsafe { libc::close(fd) };
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.close_slave();
        // SAFETY: master 只在 Drop 里关闭一次
        unsafe {
            libc::close(self.master);
        }
    }
}

/// 在 PTY 中运行命令，输出实时回调
///
/// `on_out` 收到的是原始字节（含 `\r\n` 与 ANSI），调用方负责回显与留档。
pub fn run(
    cmd: &mut Command,
    cols: u16,
    rows: u16,
    mut on_out: impl FnMut(&[u8]),
) -> Result<PtyOutcome> {
    let mut pty = Pty::open(cols, rows)?;
    let mut child = pty.spawn(cmd)?;
    // 父进程不再持有从端：子进程退出后主端读到的就是 EOF/EIO
    pty.close_slave();

    // 终端进入「弱 raw」：本地不回显、不做行规程，键盘输入原样转发给子进程
    let raw_guard = RawGuard::enter();

    let result = pump(pty.master, &mut child, &mut on_out);

    // 恢复终端（正常返回 / 错误返回都会走到这里）
    drop(raw_guard);
    result
}

/// 弱 raw 守卫：Drop 时恢复原始终端状态
struct RawGuard(Option<libc::termios>);

impl RawGuard {
    fn enter() -> RawGuard {
        RawGuard(crate::term::weak_raw_on())
    }
}

impl Drop for RawGuard {
    fn drop(&mut self) {
        if let Some(t) = self.0 {
            crate::term::restore(&t);
        }
    }
}

/// 主循环：PTY 主端 → 回调；stdin → PTY 主端；顺带收退出码
fn pump(master: RawFd, child: &mut Child, on_out: &mut impl FnMut(&[u8])) -> Result<PtyOutcome> {
    let mut collected: Vec<u8> = Vec::new();
    let mut buf = [0u8; 8192];
    let mut stdin_eof = false;
    let mut rc: Option<i32> = None;

    loop {
        let mut fds = [
            libc::pollfd {
                fd: master,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: libc::STDIN_FILENO,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let nfds: libc::nfds_t = if stdin_eof { 1 } else { 2 };
        // SAFETY: fds 是合法的 pollfd 数组
        let n = unsafe { libc::poll(fds.as_mut_ptr(), nfds, 100) };
        if n < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }

        // 主端可读 → 回显 + 收集
        if fds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            // SAFETY: buf 长度合法
            let r = unsafe { libc::read(master, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if r > 0 {
                let bytes = &buf[..r as usize];
                collected.extend_from_slice(bytes);
                on_out(bytes);
            } else if r == 0 {
                // EOF：从端全部关闭
                break;
            } else {
                let err = std::io::Error::last_os_error();
                match err.raw_os_error() {
                    Some(libc::EAGAIN) | Some(libc::EINTR) => {}
                    // 从端关闭后读主端返回 EIO —— 这是正常收尾
                    _ => break,
                }
            }
        }

        // stdin → PTY 主端（把键盘输入交给子进程）
        if !stdin_eof && fds[1].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
            // SAFETY: buf 长度合法
            let r = unsafe {
                libc::read(
                    libc::STDIN_FILENO,
                    buf.as_mut_ptr() as *mut libc::c_void,
                    buf.len(),
                )
            };
            if r > 0 {
                let mut off = 0usize;
                let want = r as usize;
                while off < want {
                    // SAFETY: 缓冲区有效
                    let w = unsafe {
                        libc::write(
                            master,
                            buf[off..].as_ptr() as *const libc::c_void,
                            want - off,
                        )
                    };
                    if w < 0 {
                        let err = std::io::Error::last_os_error();
                        match err.raw_os_error() {
                            Some(libc::EINTR) => continue,
                            _ => break,
                        }
                    }
                    if w == 0 {
                        break;
                    }
                    off += w as usize;
                }
            } else if r == 0 {
                stdin_eof = true;
            } else {
                let err = std::io::Error::last_os_error();
                if err.kind() != std::io::ErrorKind::Interrupted {
                    stdin_eof = true;
                }
            }
        }

        // 子进程是否已退出
        if rc.is_none() {
            match child.try_wait() {
                Ok(Some(status)) => rc = status.code(),
                Ok(None) => {}
                Err(_) => break,
            }
        }
    }

    let rc = match rc {
        Some(c) => c,
        None => match child.wait() {
            Ok(status) => status.code().unwrap_or(-1),
            Err(_) => -1,
        },
    };

    Ok(PtyOutcome {
        rc,
        output: String::from_utf8_lossy(&collected).to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PTY 回环：子进程写的内容必须能被父进程原样读到
    #[test]
    fn pty_round_trip_captures_output() {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg("printf 'hello-pty\\n'");
        let outcome = run(&mut cmd, 80, 24, |_| {}).expect("PTY 运行失败");
        assert_eq!(outcome.rc, 0);
        assert!(
            outcome.output.contains("hello-pty"),
            "PTY 输出缺失: {:?}",
            outcome.output
        );
    }

    /// 退出码必须如实透传
    #[test]
    fn pty_propagates_exit_code() {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg("exit 7");
        let outcome = run(&mut cmd, 80, 24, |_| {}).expect("PTY 运行失败");
        assert_eq!(outcome.rc, 7);
    }

    /// 回调必须实时拿到输出字节
    #[test]
    fn pty_streams_bytes_to_callback() {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg("printf 'abc'");
        let mut seen = Vec::new();
        let outcome = run(&mut cmd, 80, 24, |b| seen.extend_from_slice(b)).expect("PTY 运行失败");
        assert_eq!(outcome.rc, 0);
        assert!(String::from_utf8_lossy(&seen).contains("abc"));
    }
}
