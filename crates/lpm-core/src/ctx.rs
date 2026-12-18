//! 运行时上下文：主程序解析后通过环境变量交给功能模块（§7.2 exec 交接）

use crate::config::Config;
use crate::detect::{BackendKind, Model, SystemProfile};
use crate::out::ColorMode;
use std::path::PathBuf;

/// 环境变量名（模块协议的一部分）
pub mod env {
    /// 已裁决的后端
    pub const BACKEND: &str = "LPM_BACKEND";
    /// 系统模型（fixed / rolling / dynamic）
    pub const MODEL: &str = "LPM_MODEL";
    /// 发行版 ID
    pub const DISTRO_ID: &str = "LPM_DISTRO_ID";
    /// 发行版可读名
    pub const OS_PRETTY_NAME: &str = "LPM_OS_PRETTY_NAME";
    /// 系统变体（standard / transactional）
    pub const SYSTEM_VARIANT: &str = "LPM_SYSTEM_VARIANT";
    /// dry-run 开关
    pub const DRY_RUN: &str = "LPM_DRY_RUN";
    /// --yes 开关（只跳过 lpm 自身确认）
    pub const YES: &str = "LPM_YES";
    /// verbose 开关
    pub const VERBOSE: &str = "LPM_VERBOSE";
    /// 颜色模式
    pub const COLOR: &str = "LPM_COLOR";
    /// 配置文件路径
    pub const CONFIG: &str = "LPM_CONFIG";
    /// 模块目录
    pub const LIB_DIR: &str = "LPM_LIB_DIR";
}

/// lpm 运行时上下文
#[derive(Debug, Clone)]
pub struct Ctx {
    /// 当前后端
    pub backend: BackendKind,
    /// 系统画像
    pub profile: SystemProfile,
    /// `--dry-run`
    pub dry_run: bool,
    /// `--yes`（只跳过 lpm 自身确认）
    pub yes: bool,
    /// `--verbose`
    pub verbose: bool,
    /// 颜色模式
    pub color: ColorMode,
    /// 已加载的配置（可能为空：非 root 且尚未初始化）
    pub config: Option<Config>,
    /// 配置文件路径
    pub config_path: PathBuf,
    /// 模块目录
    pub lib_dir: PathBuf,
}

impl Ctx {
    /// 系统模型
    ///
    /// 优先级：配置里的 `model`（§6.2 允许手动覆盖）→ 探测结果。
    pub fn model(&self) -> Model {
        self.config
            .as_ref()
            .and_then(|c| c.config.model)
            .unwrap_or(self.profile.model)
    }

    /// 是否 root
    pub fn is_root(&self) -> bool {
        unsafe { libc::geteuid() == 0 }
    }

    /// 从环境变量装配上下文（模块侧入口）
    ///
    /// 主程序会通过环境变量把已裁决的后端与旗标传下来；
    /// 模块被单独直接调用时（开发调试），退化为就地探测。
    pub fn from_env() -> crate::error::Result<Ctx> {
        let backend = match std::env::var(env::BACKEND) {
            Ok(v) => BackendKind::from_name(&v).ok_or_else(|| {
                crate::error::usage(
                    format!("未知后端: {v}"),
                    "本版本支持的后端: zypper (openSUSE 系) / pacman (Arch 系)",
                )
            })?,
            Err(_) => resolve_backend_standalone()?,
        };

        let mut profile = crate::detect::detect_profile();
        if let Ok(id) = std::env::var(env::DISTRO_ID) {
            if !id.is_empty() {
                profile.distro_id = id;
            }
        }
        if let Ok(name) = std::env::var(env::OS_PRETTY_NAME) {
            if !name.is_empty() {
                profile.pretty_name = name;
            }
        }
        if let Ok(m) = std::env::var(env::MODEL) {
            profile.model = match m.as_str() {
                "rolling" => Model::Rolling,
                "dynamic" => Model::Dynamic,
                _ => Model::Fixed,
            };
        }
        if let Ok(v) = std::env::var(env::SYSTEM_VARIANT) {
            profile.system_variant = match v.as_str() {
                "transactional" => crate::detect::SystemVariant::Transactional,
                _ => crate::detect::SystemVariant::Standard,
            };
        }

        let verbose = env_flag(env::VERBOSE);
        let color = std::env::var(env::COLOR)
            .ok()
            .and_then(|v| ColorMode::parse(&v))
            .unwrap_or(ColorMode::Auto);
        crate::out::set_verbose(verbose);
        crate::out::set_color_mode(color);

        let config_path = crate::config_path();
        let config = crate::config::load(&config_path).ok().flatten();

        Ok(Ctx {
            backend,
            profile,
            dry_run: env_flag(env::DRY_RUN),
            yes: env_flag(env::YES),
            verbose,
            color,
            config,
            config_path,
            lib_dir: crate::lib_dir(),
        })
    }

    /// 导出给子进程的环境变量（主程序 → 模块）
    pub fn to_env(&self) -> Vec<(String, String)> {
        vec![
            (env::BACKEND.into(), self.backend.name().to_string()),
            (env::MODEL.into(), self.model().name().to_string()),
            (env::DISTRO_ID.into(), self.profile.distro_id.clone()),
            (env::OS_PRETTY_NAME.into(), self.profile.pretty_name.clone()),
            (
                env::SYSTEM_VARIANT.into(),
                self.profile.system_variant.name().to_string(),
            ),
            (env::DRY_RUN.into(), bool_str(self.dry_run)),
            (env::YES.into(), bool_str(self.yes)),
            (env::VERBOSE.into(), bool_str(self.verbose)),
            (env::COLOR.into(), self.color.name().to_string()),
            (
                env::CONFIG.into(),
                self.config_path.to_string_lossy().to_string(),
            ),
            (
                env::LIB_DIR.into(),
                self.lib_dir.to_string_lossy().to_string(),
            ),
        ]
    }
}

#[cfg(test)]
impl Ctx {
    /// 单元测试用上下文
    pub fn for_test(backend: BackendKind, model: Model) -> Ctx {
        Ctx {
            backend,
            profile: SystemProfile {
                distro_id: "test".to_string(),
                pretty_name: "Test OS".to_string(),
                native_backend: Some(backend),
                os_release_backend: Some(backend),
                model,
                system_variant: crate::detect::SystemVariant::Standard,
                version_id: String::new(),
            },
            dry_run: false,
            // 默认不带 --yes：后端命令里不应凭空出现非交互旗标
            yes: false,
            verbose: false,
            color: ColorMode::Never,
            config: None,
            config_path: std::path::PathBuf::from("/nonexistent/config.toml"),
            lib_dir: std::path::PathBuf::from("/nonexistent/lib"),
        }
    }

    /// 打开 dry-run 的测试上下文
    pub fn for_test_dry_run(backend: BackendKind, model: Model) -> Ctx {
        let mut c = Ctx::for_test(backend, model);
        c.dry_run = true;
        c
    }
}

fn env_flag(key: &str) -> bool {
    matches!(
        std::env::var(key).as_deref(),
        Ok("1") | Ok("true") | Ok("yes")
    )
}

fn bool_str(v: bool) -> String {
    if v {
        "1".to_string()
    } else {
        "0".to_string()
    }
}

/// 模块被单独调用时的后端兜底：配置记忆 → os-release 映射 → 探测
fn resolve_backend_standalone() -> crate::error::Result<BackendKind> {
    let cfg = crate::config::load(&crate::config_path()).ok().flatten();
    if let Some(name) = cfg.as_ref().and_then(|c| c.config.pac_man.as_deref()) {
        if let Some(b) = BackendKind::from_name(name) {
            return Ok(b);
        }
    }
    // 配置只记了发行版 → 按发行版家族推后端
    if let Some(os) = cfg
        .as_ref()
        .map(|c| c.config.os.as_str())
        .filter(|s| !s.is_empty())
    {
        if let Some(b) = crate::detect::backend_for_distro_id(os) {
            if crate::detect::backend_available(b) {
                return Ok(b);
            }
        }
    }
    // §7.1：os-release 映射优先于 `command -v` 探测
    let profile = crate::detect::detect_profile();
    if let Some(b) = profile.os_release_backend {
        if crate::detect::backend_available(b) {
            return Ok(b);
        }
    }
    let found = crate::detect::detect_backends();
    match found.len() {
        1 => Ok(found[0]),
        0 => Err(crate::error::LpmError::Backend {
            msg: "未检测到可用的包管理器后端。".to_string(),
            hint: "本版本支持 zypper (openSUSE 系) 与 pacman (Arch 系)；请确认后端已安装。"
                .to_string(),
        }),
        _ => Err(crate::error::usage(
            format!(
                "检测到多个后端: {}",
                found
                    .iter()
                    .map(|b| b.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            "请用 --backend <name> 明确指定，或设置 LPM_BACKEND 环境变量。",
        )),
    }
}
