//! §3.5 `/etc/lpm.d/config.toml` 读写
//!
//! 硬性要求（§3.4 / §10.2 #14）：
//! - 配置写入 = `mktemp` 临时文件 + `flock` 串行化 + `mv` 原子替换
//! - 配置文件本体由程序在**第一次 root 启动**时生成，包管理器不直接创建
//!
//! TOML 解析只实现本项目需要的子集（`key = value` / `[section]` / 字符串 / 布尔 / 整数），
//! 以保持“纯 Rust 优先，尽量减少依赖面”（§8.1）。

use crate::error::{LpmError, Result};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// §6.2 `[recovery]` 段：`-fr` 文件恢复的来源 / 镜像 / 超时 / 重试 / 校验开关
///
/// 0.x 不实现 `-fr`（依赖 §9.1 的纯 Rust 网络栈），这一段为 1.x 预留，
/// 本版本写入但不使用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryConfig {
    /// 恢复源 base URL（与 `manifest_url` 配合）
    pub base_url: String,
    /// 版本清单的 URL（空 = 从 `base_url` 派生）
    pub manifest_url: String,
    /// 镜像前缀（空 = 直接用 `base_url`）
    pub mirror_prefix: String,
    /// 代理（空 = 不使用；规格未列，保留为额外能力）
    pub proxy: Option<String>,
    /// 下载超时（秒）
    pub timeout_secs: u64,
    /// 低速保护阈值（字节/秒）
    pub low_speed_limit: u64,
    /// 低速保护的判定窗口（秒）
    pub low_speed_time_secs: u64,
    /// 重试次数
    pub retry: u32,
    /// 最大重定向次数
    pub max_redirects: u32,
    /// 是否校验 SHA256
    pub verify_sha256: bool,
}

impl Default for RecoveryConfig {
    fn default() -> Self {
        RecoveryConfig {
            base_url: crate::RECOVERY_SOURCE_DEFAULT.to_string(),
            manifest_url: String::new(),
            mirror_prefix: String::new(),
            proxy: None,
            timeout_secs: 30,
            low_speed_limit: 1024,
            low_speed_time_secs: 30,
            retry: 2,
            max_redirects: 5,
            verify_sha256: true,
        }
    }
}

/// §6.2 `[config]` 段：运行时配置
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// 发行版 ID
    pub os: String,
    /// 配置记忆的后端（§7.1 优先级链的一环）
    pub pac_man: Option<String>,
    /// 系统模型；`None` = 跟随探测结果
    ///
    /// 允许手动覆盖（便于测试），但与 `os` 的默认模型冲突时要警告。
    pub model: Option<crate::detect::Model>,
    /// true = Polkit 图形化提权；false = sudo / 直接要求 root
    pub root: bool,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        RuntimeConfig {
            os: String::new(),
            pac_man: None,
            model: None,
            root: true,
        }
    }
}

/// `/etc/lpm.d/config.toml` 的内存表示
#[derive(Debug, Clone)]
pub struct Config {
    /// `config_version`
    pub config_version: i64,
    /// `[config]`
    pub config: RuntimeConfig,
    /// `[recovery]`
    pub recovery: RecoveryConfig,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            config_version: 1,
            config: RuntimeConfig::default(),
            recovery: RecoveryConfig::default(),
        }
    }
}

/// §6.2：发行版 → 默认系统模型
pub fn default_model_for(os: &str) -> Option<crate::detect::Model> {
    use crate::detect::Model;
    match os {
        "opensuse-tumbleweed" => Some(Model::Rolling),
        "opensuse-leap" | "sles" => Some(Model::Fixed),
        "arch" | "cachyos" | "endeavouros" | "manjaro" => Some(Model::Rolling),
        "debian" | "ubuntu" | "linuxmint" => Some(Model::Fixed),
        "fedora" | "rhel" | "centos" => Some(Model::Fixed),
        "alpine" => Some(Model::Fixed),
        "nixos" => Some(Model::Dynamic),
        _ => None,
    }
}

/// §6.2：配置的 `model` 与发行版默认模型冲突时给出警告文案
///
/// 返回 `None` 表示不冲突（未知的 `os` 也算不冲突 —— 探测阶段会另行拒绝）。
pub fn model_conflict(os: &str, model: crate::detect::Model) -> Option<String> {
    use crate::detect::Model;
    let default = default_model_for(os)?;
    if default == model {
        return None;
    }
    let kind = match (default, model) {
        (Model::Rolling, Model::Fixed) => "Tumbleweed 配 fixed 可能误跑 up（滚动系统应走 rol）",
        (Model::Fixed, Model::Rolling) => "固定发行版配 rolling 可能误跑 rol（应走 up）",
        (Model::Dynamic, _) => "非 NixOS 系统配 dynamic 会走 Nix 双轨语义",
        (_, Model::Dynamic) => "NixOS 改成 dynamic 以外的模型将失去双轨语义",
        _ => "与该发行版的默认模型不一致",
    };
    Some(format!(
        "配置的 model = {} 与发行版 {os} 的默认模型 ({}) 冲突：{kind}。",
        model.name(),
        default.name()
    ))
}

/// 迷你 TOML 值
#[derive(Debug, Clone, PartialEq)]
pub enum TomlValue {
    Str(String),
    Bool(bool),
    Int(i64),
    Float(f64),
    /// 无法解析的值，按字符串原样保留
    Raw(String),
}

impl TomlValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            TomlValue::Str(s) | TomlValue::Raw(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            TomlValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        match self {
            TomlValue::Int(i) => Some(*i),
            _ => None,
        }
    }
}

/// 迷你 TOML 文档：`section -> key -> value`
pub type TomlDoc = BTreeMap<String, BTreeMap<String, TomlValue>>;

/// 解析 TOML 子集
pub fn parse_toml(text: &str) -> TomlDoc {
    let mut doc: TomlDoc = BTreeMap::new();
    let mut section = String::new();
    for raw_line in text.lines() {
        let line = strip_comment(raw_line).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if let Some(end) = line.find(']') {
                let name = line[1..end].trim().trim_matches('"').to_string();
                section = name;
                doc.entry(section.clone()).or_default();
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().trim_matches('"').to_string();
        let value = parse_value(v.trim());
        doc.entry(section.clone()).or_default().insert(key, value);
    }
    doc
}

/// 去掉行尾注释（不处理字符串内的 `#`，本项目配置不含此场景）
fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut quote = b'"';
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if b == quote {
                in_str = false;
            }
        } else if b == b'"' || b == b'\'' {
            in_str = true;
            quote = b;
        } else if b == b'#' {
            return &line[..i];
        }
    }
    line
}

fn parse_value(v: &str) -> TomlValue {
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        return TomlValue::Str(v[1..v.len() - 1].to_string());
    }
    if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
        return TomlValue::Str(v[1..v.len() - 1].to_string());
    }
    match v {
        "true" => return TomlValue::Bool(true),
        "false" => return TomlValue::Bool(false),
        _ => {}
    }
    if let Ok(i) = v.parse::<i64>() {
        return TomlValue::Int(i);
    }
    if let Ok(f) = v.parse::<f64>() {
        return TomlValue::Float(f);
    }
    TomlValue::Raw(v.to_string())
}

/// 由 TOML 文档构造配置
pub fn config_from_doc(doc: &TomlDoc) -> Config {
    let mut cfg = Config::default();
    if let Some(v) = doc
        .get("")
        .and_then(|s| s.get("config_version"))
        .and_then(|v| v.as_int())
    {
        cfg.config_version = v;
    }
    // §6.2：只认新格式 `[config]`（本版尚未发布，没有存量配置需要兼容）
    if let Some(c) = doc.get("config") {
        if let Some(v) = c.get("os").and_then(|v| v.as_str()) {
            cfg.config.os = v.to_string();
        }
        if let Some(v) = c.get("pac-man").and_then(|v| v.as_str()) {
            cfg.config.pac_man = Some(v.to_string());
        }
        if let Some(v) = c.get("model").and_then(|v| v.as_str()) {
            cfg.config.model = crate::detect::Model::from_name(v);
        }
        if let Some(v) = c.get("root").and_then(|v| v.as_bool()) {
            cfg.config.root = v;
        }
    }
    if let Some(rec) = doc.get("recovery") {
        if let Some(v) = rec.get("base_url").and_then(|v| v.as_str()) {
            cfg.recovery.base_url = v.to_string();
        }
        if let Some(v) = rec.get("manifest_url").and_then(|v| v.as_str()) {
            cfg.recovery.manifest_url = v.to_string();
        }
        if let Some(v) = rec.get("mirror_prefix").and_then(|v| v.as_str()) {
            cfg.recovery.mirror_prefix = v.to_string();
        }
        if let Some(v) = rec.get("proxy").and_then(|v| v.as_str()) {
            cfg.recovery.proxy = if v.is_empty() {
                None
            } else {
                Some(v.to_string())
            };
        }
        if let Some(v) = rec.get("timeout_secs").and_then(|v| v.as_int()) {
            cfg.recovery.timeout_secs = v.max(1) as u64;
        }
        if let Some(v) = rec.get("low_speed_limit").and_then(|v| v.as_int()) {
            cfg.recovery.low_speed_limit = v.max(0) as u64;
        }
        if let Some(v) = rec.get("low_speed_time_secs").and_then(|v| v.as_int()) {
            cfg.recovery.low_speed_time_secs = v.max(1) as u64;
        }
        if let Some(v) = rec.get("retry").and_then(|v| v.as_int()) {
            cfg.recovery.retry = v.max(0) as u32;
        }
        if let Some(v) = rec.get("max_redirects").and_then(|v| v.as_int()) {
            cfg.recovery.max_redirects = v.max(0) as u32;
        }
        if let Some(v) = rec.get("verify_sha256").and_then(|v| v.as_bool()) {
            cfg.recovery.verify_sha256 = v;
        }
    }
    cfg
}

/// 序列化配置（§3.5 的文件格式）
pub fn config_to_toml(cfg: &Config) -> String {
    let mut s = String::new();
    s.push_str("config_version = ");
    s.push_str(&cfg.config_version.to_string());
    s.push_str("\n\n[config]\n");
    s.push_str(&format!("os = \"{}\"\n", escape(&cfg.config.os)));
    s.push_str(&format!(
        "pac-man = \"{}\"\n",
        escape(cfg.config.pac_man.as_deref().unwrap_or(""))
    ));
    if let Some(m) = cfg.config.model {
        s.push_str(&format!("model = \"{}\"\n", m.name()));
    }
    s.push_str(&format!("root = {}\n", cfg.config.root));
    s.push_str("\n[recovery]\n");
    s.push_str(&format!(
        "base_url = \"{}\"\n",
        escape(&cfg.recovery.base_url)
    ));
    s.push_str(&format!(
        "manifest_url = \"{}\"\n",
        escape(&cfg.recovery.manifest_url)
    ));
    s.push_str(&format!(
        "mirror_prefix = \"{}\"\n",
        escape(&cfg.recovery.mirror_prefix)
    ));
    s.push_str(&format!(
        "proxy = \"{}\"\n",
        escape(cfg.recovery.proxy.as_deref().unwrap_or(""))
    ));
    s.push_str(&format!("timeout_secs = {}\n", cfg.recovery.timeout_secs));
    s.push_str(&format!(
        "low_speed_limit = {}\n",
        cfg.recovery.low_speed_limit
    ));
    s.push_str(&format!(
        "low_speed_time_secs = {}\n",
        cfg.recovery.low_speed_time_secs
    ));
    s.push_str(&format!("retry = {}\n", cfg.recovery.retry));
    s.push_str(&format!("max_redirects = {}\n", cfg.recovery.max_redirects));
    s.push_str(&format!("verify_sha256 = {}\n", cfg.recovery.verify_sha256));
    s
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 读取配置；文件不存在返回 `Ok(None)`
pub fn load(path: &Path) -> Result<Option<Config>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(config_from_doc(&parse_toml(&text)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(LpmError::Io {
            msg: format!("读取 {} 失败: {e}", path.display()),
        }),
    }
}

/// §3.4 / §10.2 #14 原子写：`flock` 串行化 + 临时文件 + `mv` 原子替换
pub fn save_atomic(path: &Path, cfg: &Config) -> Result<()> {
    let dir = path.parent().ok_or_else(|| LpmError::Io {
        msg: format!("配置路径 {} 没有父目录", path.display()),
    })?;
    std::fs::create_dir_all(dir).map_err(|e| LpmError::Io {
        msg: format!("创建目录 {} 失败: {e}", dir.display()),
    })?;

    let lock_path = dir.join(".config.lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| LpmError::Io {
            msg: format!("打开锁文件 {} 失败: {e}", lock_path.display()),
        })?;
    let lock_fd = std::os::unix::io::AsRawFd::as_raw_fd(&lock);
    // 阻塞等待锁，避免并发读改写竞态
    if unsafe { libc::flock(lock_fd, libc::LOCK_EX) } != 0 {
        return Err(LpmError::Io {
            msg: format!("获取锁 {} 失败", lock_path.display()),
        });
    }

    let result = (|| -> Result<()> {
        let tmp = tmp_path(dir);
        {
            let mut f = std::fs::File::create(&tmp).map_err(|e| LpmError::Io {
                msg: format!("创建临时文件 {} 失败: {e}", tmp.display()),
            })?;
            f.write_all(config_to_toml(cfg).as_bytes())
                .map_err(|e| LpmError::Io {
                    msg: format!("写临时文件失败: {e}"),
                })?;
            f.sync_all().ok();
        }
        // 0644
        set_mode(&tmp, 0o644);
        // root:root（仅在有权限时；失败不阻断）
        chown_root(&tmp);
        std::fs::rename(&tmp, path).map_err(|e| LpmError::Io {
            msg: format!("原子替换 {} 失败: {e}", path.display()),
        })?;
        Ok(())
    })();

    unsafe { libc::flock(lock_fd, libc::LOCK_UN) };
    result
}

/// §3.5 `.packsave` 交接：安装后若 `config.toml` 缺失而 `.packsave` 存在 → 恢复
pub fn restore_packsave(path: &Path) -> Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    let packsave = packsave_path(path);
    if !packsave.exists() {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    std::fs::rename(&packsave, path).map_err(|e| LpmError::Io {
        msg: format!("恢复 {} 失败: {e}", path.display()),
    })?;
    Ok(true)
}

/// §3.5 `.packsave` 路径
pub fn packsave_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(crate::CONFIG_PACKSAVE_SUFFIX);
    PathBuf::from(s)
}

fn tmp_path(dir: &Path) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    dir.join(format!(".config.{pid}.{nanos}.tmp"))
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

fn chown_root(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes());
    if let Ok(c) = c {
        unsafe {
            libc::chown(c.as_ptr(), 0, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spec_config_shape() {
        let text = r#"
config_version = 1

[config]
os = "opensuse-tumbleweed"   # 注释
pac-man = "zypper"
model = "rolling"
root = true

[recovery]
base_url = "https://example.invalid/exes"
timeout_secs = 30
verify_sha256 = true
"#;
        let cfg = config_from_doc(&parse_toml(text));
        assert_eq!(cfg.config_version, 1);
        assert_eq!(cfg.config.os, "opensuse-tumbleweed");
        assert_eq!(cfg.config.pac_man.as_deref(), Some("zypper"));
        assert_eq!(cfg.config.model, Some(crate::detect::Model::Rolling));
        assert!(cfg.config.root);
        assert_eq!(cfg.recovery.base_url, "https://example.invalid/exes");
        assert!(cfg.recovery.verify_sha256);
    }

    #[test]
    fn roundtrip_preserves_values() {
        let recovery = RecoveryConfig {
            base_url: "https://example.invalid/exes".into(),
            manifest_url: "https://example.invalid/manifest.toml".into(),
            mirror_prefix: "mirror/".into(),
            timeout_secs: 45,
            verify_sha256: false,
            ..Default::default()
        };
        let cfg = Config {
            config: RuntimeConfig {
                os: "arch".into(),
                pac_man: Some("pacman".into()),
                model: Some(crate::detect::Model::Rolling),
                root: false,
            },
            recovery,
            ..Default::default()
        };
        let text = config_to_toml(&cfg);
        let back = config_from_doc(&parse_toml(&text));
        assert_eq!(back.config.os, "arch");
        assert_eq!(back.config.pac_man.as_deref(), Some("pacman"));
        assert_eq!(back.config.model, Some(crate::detect::Model::Rolling));
        assert!(!back.config.root);
        assert_eq!(back.recovery.base_url, "https://example.invalid/exes");
        assert_eq!(
            back.recovery.manifest_url,
            "https://example.invalid/manifest.toml"
        );
        assert_eq!(back.recovery.mirror_prefix, "mirror/");
        assert_eq!(back.recovery.timeout_secs, 45);
        assert!(!back.recovery.verify_sha256);
    }

    #[test]
    fn model_conflict_is_detected() {
        use crate::detect::Model;
        // Tumbleweed 默认 rolling，配 fixed → 冲突
        assert!(model_conflict("opensuse-tumbleweed", Model::Fixed).is_some());
        // 一致 → 不冲突
        assert!(model_conflict("opensuse-tumbleweed", Model::Rolling).is_none());
        assert!(model_conflict("opensuse-leap", Model::Fixed).is_none());
        // nixos 默认 dynamic，配 fixed → 警告
        assert!(model_conflict("nixos", Model::Fixed).is_some());
        // 未知 os → 不作判断
        assert!(model_conflict("whatever", Model::Fixed).is_none());
    }

    #[test]
    fn comment_inside_value_is_kept_when_quoted() {
        let doc = parse_toml("a = \"x # y\"\n");
        assert_eq!(
            doc.get("")
                .and_then(|s| s.get("a"))
                .and_then(|v| v.as_str()),
            Some("x # y")
        );
    }
}
