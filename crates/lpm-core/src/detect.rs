//! §3.1 后端探测 与 §3.2 系统画像
//!
//! 原则（§3.1）：**二进制存在 ≠ 后端可用**，每个候选必须验状态目录或轻量命令。
//! 禁止 `ls /usr/bin | grep`（nix 在 `/nix/var/nix/profiles/*/bin` 等非标准路径）。

use crate::osinfo::OsRelease;
use std::path::Path;

/// §3.1 / §4 支持的后端。
///
/// 本版本（26.1）只实现 zypper 与 pacman；apt / dnf / nix / apk 属于
/// 后续版本范围，出现时一律按“已知未实现”处理（§10.2 #7），
/// 绝不当作已支持自动选中。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackendKind {
    /// openSUSE 系（Leap / Tumbleweed / SLES）
    Zypper,
    /// Arch 系（Arch / CachyOS / EndeavourOS / Manjaro）
    Pacman,
}

impl BackendKind {
    /// 本版本实现的后端白名单
    pub const ALL: [BackendKind; 2] = [BackendKind::Zypper, BackendKind::Pacman];

    pub fn name(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper",
            BackendKind::Pacman => "pacman",
        }
    }

    /// 从名字解析（只接受白名单）
    pub fn from_name(s: &str) -> Option<BackendKind> {
        match s.trim() {
            "zypper" => Some(BackendKind::Zypper),
            "pacman" => Some(BackendKind::Pacman),
            _ => None,
        }
    }

    /// 后端状态目录（§3.1 探测依据）
    pub fn state_dir(self) -> &'static str {
        match self {
            BackendKind::Zypper => "/var/lib/zypp",
            BackendKind::Pacman => "/var/lib/pacman",
        }
    }

    /// 可执行文件名
    pub fn binary(self) -> &'static str {
        self.name()
    }

    /// §4 语义矩阵里的等价原生命令（用于帮助文案与指路）
    pub fn native_install(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper in <包名...>",
            BackendKind::Pacman => "pacman -S <包名...>",
        }
    }

    pub fn native_remove(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper rm -R <包名...>",
            BackendKind::Pacman => "pacman -R <包名...>",
        }
    }

    pub fn native_update(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper up",
            BackendKind::Pacman => "pacman -Syu",
        }
    }

    pub fn native_rolling(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper dup",
            BackendKind::Pacman => "pacman -Syu",
        }
    }

    pub fn native_refresh(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper ref",
            BackendKind::Pacman => "pacman -Sy",
        }
    }

    pub fn native_search(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper se <关键字>",
            BackendKind::Pacman => "pacman -Ss <关键字>",
        }
    }

    pub fn native_info(self) -> &'static str {
        match self {
            BackendKind::Zypper => "zypper info <包名>",
            BackendKind::Pacman => "pacman -Si <包名>",
        }
    }
}

impl std::fmt::Display for BackendKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// §3.2 MODEL：这台机器当前的更新策略（fixed / rolling / dynamic）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Model {
    /// 固定版本发行版
    #[default]
    Fixed,
    /// 滚动发行版
    Rolling,
    /// 动态（nix）
    Dynamic,
}

impl Model {
    /// 配置里的 `model` 字段（fixed / rolling / dynamic）
    pub fn from_name(s: &str) -> Option<Model> {
        match s.trim() {
            "fixed" => Some(Model::Fixed),
            "rolling" => Some(Model::Rolling),
            "dynamic" => Some(Model::Dynamic),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Model::Fixed => "fixed",
            Model::Rolling => "rolling",
            Model::Dynamic => "dynamic",
        }
    }
}

/// §3.2 SYSTEM_VARIANT
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemVariant {
    #[default]
    Standard,
    Transactional,
}

impl SystemVariant {
    pub fn name(self) -> &'static str {
        match self {
            SystemVariant::Standard => "standard",
            SystemVariant::Transactional => "transactional",
        }
    }
}

/// §3.2 系统画像
#[derive(Debug, Clone, Default)]
pub struct SystemProfile {
    /// DISTRO_ID：`$ID` 原值
    pub distro_id: String,
    /// OS_PRETTY_NAME
    pub pretty_name: String,
    /// NATIVE_BACKEND：生效的原生后端（配置可覆盖 os-release 的映射）
    pub native_backend: Option<BackendKind>,
    /// §7.1：纯粹由 `/etc/os-release` 映射出的后端（**配置不能覆盖**）
    ///
    /// §7.1 明确「在同时安装多个包管理器的测试机上，必须优先 `/etc/os-release`，
    /// 不能被 `command -v` 误导向其他后端」。要满足这条，os-release 的映射结果
    /// 必须独立保存 —— 否则配置文件里的 `pac_man` 会把它顶掉。
    pub os_release_backend: Option<BackendKind>,
    /// MODEL
    pub model: Model,
    /// SYSTEM_VARIANT
    pub system_variant: SystemVariant,
    /// 版本号（openSUSE Leap 判定变体用）
    pub version_id: String,
}

impl SystemProfile {
    /// 人类可读的系统名（拒绝文案用）
    pub fn display_name(&self) -> String {
        if self.pretty_name.is_empty() {
            if self.distro_id.is_empty() {
                "未知系统".to_string()
            } else {
                self.distro_id.clone()
            }
        } else {
            self.pretty_name.clone()
        }
    }

    /// §3.5 支持白名单：当前版本只认 zypper 与 pacman 系
    pub fn supported_backend(&self) -> Option<BackendKind> {
        self.native_backend
    }
}

/// §7.1：发行版 ID → 原生后端
///
/// 与 os-release 映射共用同一张表；配置里只记了发行版、没记后端时也走这里。
pub fn backend_for_distro_id(distro_id: &str) -> Option<BackendKind> {
    match distro_id {
        "opensuse-leap" | "opensuse-tumbleweed" | "sles" => Some(BackendKind::Zypper),
        "arch" | "cachyos" | "endeavouros" | "manjaro" => Some(BackendKind::Pacman),
        _ => None,
    }
}

/// §3.5 支持白名单
///
/// 本版本（26.1）只实现 zypper 与 pacman 两个后端，因此受支持的发行版
/// 只有这两个家族；其余发行版一律按 `E_UNSUPPORTED_SYSTEM` 拒绝，
/// 而不是静默降级（宪法二）。
pub fn is_supported_distro(distro_id: &str) -> bool {
    matches!(
        distro_id,
        "opensuse-leap"
            | "opensuse-tumbleweed"
            | "sles"
            | "arch"
            | "cachyos"
            | "endeavouros"
            | "manjaro"
    )
}

/// §7.1：`/etc/os-release` → (原生后端, 系统模型)
///
/// 这层映射**独立于配置**：`resolve_backend` 的优先级链是
/// `--backend` > `--choose` > 环境变量/配置记忆 > **os-release 映射** > 单/多后端探测。
///
/// nix 后端（以及 NixOS 这台机器）属于 1.x 范围：这里只标出 `model = dynamic`，
/// 后端留空 → 走 `E_UNSUPPORTED_SYSTEM`（宪法二：宁可拒绝，不可静默降级）。
pub fn map_os_release(os: &OsRelease) -> (Option<BackendKind>, Model) {
    match os.id.as_str() {
        "opensuse-leap" | "sles" => (Some(BackendKind::Zypper), Model::Fixed),
        "opensuse-tumbleweed" => (Some(BackendKind::Zypper), Model::Rolling),
        "arch" | "cachyos" | "endeavouros" | "manjaro" => {
            (Some(BackendKind::Pacman), Model::Rolling)
        }
        // §12 #9：NixOS 识别为 model = "dynamic"（nix 后端 1.x 才实现）
        "nixos" => (None, Model::Dynamic),
        _ => (None, Model::Fixed),
    }
}

/// §7.1：SUSE 家族按发行版 ID 判定固定 / 滚动
///
/// `ID_LIKE=suse` 的发行版不少（Leap / SLES / SLE Micro / 滚动版），
/// 不能一律当滚动 —— Leap 系是固定版本。
fn suse_model_for(distro_id: &str) -> Model {
    if distro_id.contains("leap")
        || distro_id.contains("sles")
        || distro_id.contains("sled")
        || distro_id.contains("sle-micro")
    {
        Model::Fixed
    } else {
        Model::Rolling
    }
}

/// §3.2 由 os-release 推导系统画像
pub fn profile_from_osrelease(os: &OsRelease) -> SystemProfile {
    let (mut backend, mut model) = map_os_release(os);

    // ID_LIKE 兜底 → 仍拿不到就交给 detect_backends 的结果
    //
    // 例：CachyOS 是 `ID=cachyos`（本表已收录），而各类 Arch 衍生版常见
    // `ID_LIKE=arch`；SUSE 系衍生版常见 `ID_LIKE=suse`。
    if backend.is_none() && model != Model::Dynamic {
        for like in &os.id_like {
            match like.as_str() {
                "arch" => {
                    backend = Some(BackendKind::Pacman);
                    model = Model::Rolling;
                    break;
                }
                "opensuse" | "suse" => {
                    backend = Some(BackendKind::Zypper);
                    model = suse_model_for(os.id.as_str());
                    break;
                }
                _ => {}
            }
        }
    }

    SystemProfile {
        distro_id: os.id.clone(),
        pretty_name: os.pretty_name.clone(),
        version_id: os.version_id.clone(),
        model,
        system_variant: detect_system_variant(),
        native_backend: backend,
        os_release_backend: backend,
    }
}

/// transactional 判定（§10.2 #9）
///
/// 不能用 `/usr/lib/sysimage` 单独判定：普通 openSUSE Tumbleweed 上该目录
/// 同样存在，必须靠事务更新器 / 事务属性。
fn detect_system_variant() -> SystemVariant {
    if Path::new("/etc/transactional-update").exists()
        || Path::new("/etc/transactional-update.d").exists()
        || which("transactional-update").is_some()
    {
        return SystemVariant::Transactional;
    }
    if let Some(out) = run_capture_stdout("systemctl", &["show", "-p", "Transactional", "--value"])
    {
        if out.trim() == "yes" {
            return SystemVariant::Transactional;
        }
    }
    SystemVariant::Standard
}

/// 探测本机可用的后端（二进制存在 **且** 状态目录存在）
pub fn detect_backends() -> Vec<BackendKind> {
    BackendKind::ALL
        .iter()
        .copied()
        .filter(|b| backend_available(*b))
        .collect()
}

/// 单个后端是否真的可用
pub fn backend_available(kind: BackendKind) -> bool {
    which(kind.binary()).is_some() && Path::new(kind.state_dir()).is_dir()
}

/// 在 PATH 中查找可执行文件（禁止 `ls /usr/bin | grep`）
pub fn which(program: &str) -> Option<std::path::PathBuf> {
    if program.contains('/') {
        let p = Path::new(program);
        return if p.is_file() {
            Some(p.to_path_buf())
        } else {
            None
        };
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let cand = dir.join(program);
        if cand.is_file() && is_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

fn run_capture_stdout(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// §3.2 系统画像（读本机 os-release）
pub fn detect_profile() -> SystemProfile {
    profile_from_osrelease(&crate::osinfo::load())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osinfo::parse_os_release;

    #[test]
    fn tumbleweed_is_rolling_zypper() {
        let os = parse_os_release("ID=opensuse-tumbleweed\nPRETTY_NAME=openSUSE Tumbleweed\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.native_backend, Some(BackendKind::Zypper));
        assert_eq!(p.model, Model::Rolling);
    }

    #[test]
    fn leap_is_fixed_zypper() {
        let os = parse_os_release("ID=opensuse-leap\nPRETTY_NAME=openSUSE Leap 15.6\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.native_backend, Some(BackendKind::Zypper));
        assert_eq!(p.model, Model::Fixed);
    }

    #[test]
    fn arch_family_is_rolling_pacman() {
        for id in ["arch", "cachyos", "endeavouros", "manjaro"] {
            let os = parse_os_release(&format!("ID={id}\n"));
            let p = profile_from_osrelease(&os);
            assert_eq!(p.native_backend, Some(BackendKind::Pacman), "{id}");
            assert_eq!(p.model, Model::Rolling, "{id}");
        }
    }

    #[test]
    fn unknown_distro_has_no_native_backend() {
        let os = parse_os_release("ID=plan9\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.native_backend, None);
    }

    #[test]
    fn os_release_backend_is_kept_alongside_effective_backend() {
        // §7.1：os-release 的映射结果必须独立保存，不能被配置顶掉
        let os = parse_os_release("ID=opensuse-tumbleweed\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.os_release_backend, Some(BackendKind::Zypper));
        assert_eq!(p.native_backend, Some(BackendKind::Zypper));
    }

    #[test]
    fn cachyos_with_id_like_arch_is_pacman_rolling() {
        // §12 #9：CachyOS（ID_LIKE=arch）识别为 pacman / rolling
        let os = parse_os_release("ID=cachyos\nID_LIKE=arch\nPRETTY_NAME=\"CachyOS\"\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.os_release_backend, Some(BackendKind::Pacman));
        assert_eq!(p.model, Model::Rolling);
    }

    #[test]
    fn id_like_arch_derivative_is_pacman() {
        // 只给 ID_LIKE=arch 的衍生版也要落到 pacman
        let os = parse_os_release("ID=somearch\nID_LIKE=arch\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.os_release_backend, Some(BackendKind::Pacman));
        assert_eq!(p.model, Model::Rolling);
    }

    #[test]
    fn id_like_suse_leap_family_is_fixed() {
        // ID_LIKE=suse 不能一律当滚动：Leap 系是固定版本
        let os = parse_os_release("ID=sle-micro\nID_LIKE=suse\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.os_release_backend, Some(BackendKind::Zypper));
        assert_eq!(p.model, Model::Fixed);
    }

    #[test]
    fn nixos_is_dynamic_model_without_backend() {
        // §12 #9：NixOS → model = dynamic；nix 后端 1.x 才实现，这里不给后端
        let os = parse_os_release("ID=nixos\nPRETTY_NAME=\"NixOS\"\n");
        let p = profile_from_osrelease(&os);
        assert_eq!(p.model, Model::Dynamic);
        assert_eq!(p.os_release_backend, None);
    }

    #[test]
    fn distro_id_maps_to_backend() {
        assert_eq!(
            backend_for_distro_id("opensuse-leap"),
            Some(BackendKind::Zypper)
        );
        assert_eq!(
            backend_for_distro_id("opensuse-tumbleweed"),
            Some(BackendKind::Zypper)
        );
        assert_eq!(backend_for_distro_id("arch"), Some(BackendKind::Pacman));
        assert_eq!(backend_for_distro_id("cachyos"), Some(BackendKind::Pacman));
        assert_eq!(backend_for_distro_id("fedora"), None);
        assert_eq!(backend_for_distro_id("nixos"), None);
    }

    #[test]
    fn backend_whitelist_is_strict() {
        assert_eq!(BackendKind::from_name("zypper"), Some(BackendKind::Zypper));
        assert_eq!(BackendKind::from_name("pacman"), Some(BackendKind::Pacman));
        assert_eq!(BackendKind::from_name("apt"), None);
        assert_eq!(BackendKind::from_name("dnf"), None);
        assert_eq!(BackendKind::from_name("nix"), None);
    }
}
