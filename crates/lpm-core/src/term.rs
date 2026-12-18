//! 终端能力：TTY 检测、raw 模式、窗口尺寸、信号兜底
//!
//! 附录 A #3/#4 的 Rust 落点：任何退出路径都必须恢复终端；
//! cleanup 只做恢复动作，绝不 `exit 0` 吞掉真实退出码。

use std::sync::OnceLock;

pub const STDIN_FILENO: i32 = libc::STDIN_FILENO;
pub const STDOUT_FILENO: i32 = libc::STDOUT_FILENO;
pub const STDERR_FILENO: i32 = libc::STDERR_FILENO;

/// 是否是终端
pub fn is_tty(fd: i32) -> bool {
    unsafe { libc::isatty(fd) == 1 }
}

/// stdin 是否是终端
pub fn stdin_is_tty() -> bool {
    is_tty(STDIN_FILENO)
}

/// stdout 是否是终端
pub fn stdout_is_tty() -> bool {
    is_tty(STDOUT_FILENO)
}

/// 终端宽度（列数），非终端时回退 80
pub fn term_cols() -> u16 {
    term_size().1
}

/// 终端高度（行数），非终端时回退 24
pub fn term_rows() -> u16 {
    term_size().0
}

/// (行, 列)
pub fn term_size() -> (u16, u16) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::ioctl(STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) };
    if rc == 0 && ws.ws_col > 0 {
        (ws.ws_row.max(1), ws.ws_col)
    } else {
        (24, 80)
    }
}

static SAVED_TERMIOS: OnceLock<libc::termios> = OnceLock::new();

/// 临时切到「弱 raw」，返回原始 termios（`None` 表示当前不是终端）
///
/// 与 [`TerminalGuard::enter_raw`] 的区别：弱 raw **保留** `OPOST`（输出换行
/// 处理照常），只关掉回显、规范模式与 `ISIG`。
///
/// 用途：PTY 桥（[`crate::pty`]）需要把键盘输入原样转发给子进程 ——
/// 本地回显会让用户看到两份输入，`ISIG` 会让 Ctrl-C 打断父进程而不是子进程。
pub fn weak_raw_on() -> Option<libc::termios> {
    if !stdin_is_tty() {
        return None;
    }
    let mut orig: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(STDIN_FILENO, &mut orig) } != 0 {
        return None;
    }
    // 记录原始状态，供信号兜底恢复
    let _ = SAVED_TERMIOS.set(orig);

    let mut raw = orig;
    raw.c_lflag &= !(libc::ECHO | libc::ECHONL | libc::ICANON | libc::ISIG | libc::IEXTEN);
    raw.c_iflag &= !(libc::IXON);
    raw.c_cc[libc::VMIN] = 1;
    raw.c_cc[libc::VTIME] = 0;

    if unsafe { libc::tcsetattr(STDIN_FILENO, libc::TCSANOW, &raw) } != 0 {
        return None;
    }
    Some(orig)
}

/// 恢复终端状态
pub fn restore(saved: &libc::termios) {
    unsafe {
        libc::tcsetattr(STDIN_FILENO, libc::TCSANOW, saved);
    }
}

/// SIGINT / SIGTERM 兜底：恢复终端后以 130 / 143 退出。
///
/// raw 模式下我们关掉了 ISIG，Ctrl+C 由按键循环自行处理；
/// 这里覆盖的是 PTY 桥执行期间被信号打断的路径。
pub fn install_signal_guard() {
    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_sigint as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            handle_sigterm as *const () as libc::sighandler_t,
        );
    }
}

extern "C" fn handle_sigint(_sig: libc::c_int) {
    restore_terminal_from_signal();
    unsafe { libc::_exit(130) };
}

extern "C" fn handle_sigterm(_sig: libc::c_int) {
    restore_terminal_from_signal();
    unsafe { libc::_exit(143) };
}

/// 信号上下文里只做 async-signal-safe 的动作：写转义序列 + 复位 termios
fn restore_terminal_from_signal() {
    if let Some(t) = SAVED_TERMIOS.get() {
        unsafe {
            libc::tcsetattr(STDIN_FILENO, libc::TCSANOW, t);
        }
    }
    let seq: &[u8] = b"\x1b[?25h\x1b[?1049l\x1b[0m";
    unsafe {
        libc::write(
            STDOUT_FILENO,
            seq.as_ptr() as *const libc::c_void,
            seq.len(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn term_size_has_sane_fallback() {
        let (rows, cols) = term_size();
        assert!(rows > 0 && cols > 0);
    }
}
