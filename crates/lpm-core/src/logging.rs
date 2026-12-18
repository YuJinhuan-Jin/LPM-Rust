//! 操作日志（§2.1 动词执行留痕）
//!
//! 落盘位置：`/var/lpm/log/`（可用 `LPM_LOG_DIR` 覆盖，便于开发与自测）。
//! 文件名：`<命令>-<YYYYmmdd-HHMMSS>.log`。
//!
//! 约定：
//! - 日志是**留痕**，不是控制通道：写不进去只降级提示，绝不影响操作本身；
//! - 目录不可写（例如非 root）→ 本次操作不落盘，并在终端明确告知；
//! - 日志正文去掉 ANSI 转义与 `\r`，保证可读、可 grep；
//! - 头部记录命令 / 等价原生命令 / 后端 / 系统 / 模型 / 时间 / 运行用户，
//!   尾部记录退出码与耗时 —— 一份日志能独立还原「当时发生了什么」。

use crate::ctx::Ctx;
use crate::exec::clean_log;
use crate::out;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// 默认日志目录
pub const LOG_DIR_DEFAULT: &str = "/var/lpm/log";

/// 日志目录（`LPM_LOG_DIR` 可覆盖）
pub fn log_dir() -> PathBuf {
    match std::env::var_os("LPM_LOG_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(LOG_DIR_DEFAULT),
    }
}

/// 本地时间（精度到秒）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
}

/// 取当前本地时间
pub fn local_now() -> LocalTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: tm 是有效的输出缓冲，localtime_r 是线程安全的
    let ok = unsafe { !libc::localtime_r(&secs, &mut tm).is_null() };
    if !ok {
        return LocalTime {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            min: 0,
            sec: 0,
        };
    }
    LocalTime {
        year: tm.tm_year as i32 + 1900,
        month: tm.tm_mon as u32 + 1,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        min: tm.tm_min as u32,
        sec: tm.tm_sec as u32,
    }
}

impl LocalTime {
    /// `2026-12-15 21:45:03`
    pub fn stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.min, self.sec
        )
    }

    /// `20261215-214503`
    pub fn compact(&self) -> String {
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.min, self.sec
        )
    }
}

/// 一次操作的日志会话
pub struct LogSession {
    path: PathBuf,
    file: File,
    started: Instant,
    rc: Option<i32>,
    closed: bool,
}

impl LogSession {
    /// 开启一次日志会话
    ///
    /// 目录不可写 / 文件打不开时返回 `None`（调用方负责降级提示）。
    pub fn start(command: &str, ctx: &Ctx, native_cmd: &str) -> Option<LogSession> {
        let dir = log_dir();
        if let Err(e) = ensure_dir(&dir) {
            out::warn(format!(
                "无法准备日志目录 {}（{e}）；本次操作不落盘。",
                dir.display()
            ));
            return None;
        }
        let now = local_now();
        let base = format!("{command}-{}", now.compact());
        let mut path = dir.join(format!("{base}.log"));
        let mut n = 1;
        while path.exists() && n <= 100 {
            path = dir.join(format!("{base}.{n}.log"));
            n += 1;
        }
        let file = match OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) => {
                out::warn(format!(
                    "无法创建日志文件 {}（{e}）；本次操作不落盘。",
                    path.display()
                ));
                return None;
            }
        };
        let mut s = LogSession {
            path,
            file,
            started: Instant::now(),
            rc: None,
            closed: false,
        };
        s.write_header(command, ctx, native_cmd, &now);
        Some(s)
    }

    /// 日志文件路径
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 追加一段输出（自动去掉 ANSI 与 `\r`）
    pub fn append(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let cleaned = clean_log(text);
        let _ = self.file.write_all(cleaned.as_bytes());
        let _ = self.file.flush();
    }

    /// 追加原始字节（PTY 实时输出用）
    pub fn append_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(bytes);
        self.append(&text);
    }

    /// 记录后端退出码
    pub fn note_rc(&mut self, rc: i32) {
        self.rc = Some(rc);
    }

    /// 写收尾（幂等）
    pub fn finish(mut self) {
        self.close();
    }

    fn write_header(&mut self, command: &str, ctx: &Ctx, native_cmd: &str, now: &LocalTime) {
        let uid = unsafe { libc::geteuid() };
        let user = unsafe { libc::getpwuid(uid) };
        let user_name = if user.is_null() {
            format!("uid={uid}")
        } else {
            // SAFETY: getpwuid 返回的静态结构在有效期内只读
            let name = unsafe { std::ffi::CStr::from_ptr((*user).pw_name) };
            format!("{} (uid={uid})", name.to_string_lossy())
        };
        let header = format!(
            "# lpm-rs {} 操作日志\n\
             # 命令: {command}\n\
             # 等价原生命令: {native_cmd}\n\
             # 后端: {}\n\
             # 系统: {} ({})\n\
             # 模型: {}\n\
             # 开始时间: {}\n\
             # 运行用户: {user_name}\n\
             # 日志文件: {}\n\
             {}\n",
            crate::version(),
            ctx.backend.name(),
            ctx.profile.display_name(),
            ctx.profile.distro_id,
            ctx.model().name(),
            now.stamp(),
            self.path.display(),
            SEPARATOR,
        );
        let _ = self.file.write_all(header.as_bytes());
        let _ = self.file.flush();
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        let elapsed = self.started.elapsed().as_secs_f64();
        let footer = format!(
            "{SEPARATOR}\n\
             # 结束时间: {}\n\
             # 退出码: {}\n\
             # 耗时: {elapsed:.2} 秒\n",
            local_now().stamp(),
            self.rc
                .map(|c| c.to_string())
                .unwrap_or_else(|| "未记录".to_string()),
        );
        let _ = self.file.write_all(footer.as_bytes());
        let _ = self.file.flush();
    }
}

impl Drop for LogSession {
    fn drop(&mut self) {
        self.close();
    }
}

/// 分隔线
const SEPARATOR: &str = "------------------------------------------------------------";

/// 确保日志目录存在（0700：日志只有 root 能看）
fn ensure_dir(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_formats() {
        let t = LocalTime {
            year: 2026,
            month: 12,
            day: 15,
            hour: 21,
            min: 45,
            sec: 3,
        };
        assert_eq!(t.stamp(), "2026-12-15 21:45:03");
        assert_eq!(t.compact(), "20261215-214503");
    }

    #[test]
    fn local_now_is_sane() {
        let t = local_now();
        assert!(t.year >= 2020, "年份异常: {t:?}");
        assert!((1..=12).contains(&t.month));
        assert!((1..=31).contains(&t.day));
        assert!(t.hour < 24 && t.min < 60 && t.sec < 60);
    }

    /// 涉及 `LPM_LOG_DIR` 的测试必须串行 —— 环境变量是进程全局的
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn log_dir_honours_env_override() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // 测试环境下用临时目录，避免污染真实 /var/lpm/log
        let dir = std::env::temp_dir().join("lpm-log-test");
        std::env::set_var("LPM_LOG_DIR", &dir);
        assert_eq!(log_dir(), dir);
        std::env::remove_var("LPM_LOG_DIR");
    }

    #[test]
    fn session_writes_header_and_footer() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("lpm-log-test-{}", std::process::id()));
        std::env::set_var("LPM_LOG_DIR", &dir);
        let ctx = Ctx::for_test(
            crate::detect::BackendKind::Zypper,
            crate::detect::Model::Fixed,
        );
        let session = LogSession::start("unit-test", &ctx, "zypper up").expect("日志会话应可创建");
        let mut session = session;
        session.append("hello \x1b[31mworld\x1b[0m\r\n");
        session.note_rc(0);
        let path = session.path().to_path_buf();
        session.finish();

        let text = std::fs::read_to_string(&path).expect("日志应可读");
        assert!(text.contains("# 命令: unit-test"));
        assert!(text.contains("zypper up"));
        assert!(text.contains("hello world"));
        assert!(!text.contains('\x1b'), "ANSI 转义应被剥掉");
        assert!(text.contains("# 退出码: 0"));

        let _ = std::fs::remove_dir_all(&dir);
        std::env::remove_var("LPM_LOG_DIR");
    }
}
