//! §7.4 `-fr / --file-recovery`：补全缺失模块 ELF
//!
//! 流程（§7.4 第 5 条）：临时文件 → SHA256 校验 → ELF 架构/ABI 检查 →
//! `chmod 0755` → 原子替换。
//!
//! 恢复源 / 代理 / 超时 / 校验开关全部从 `/etc/lpm.d/config.toml` 读取，
//! **禁止硬编码 GitHub 直连**（§7.4 第 6 条）。

use crate::error::{backend_err, LpmError, Result};
use crate::manifest::{self, Manifest};
use crate::out;
use std::path::{Path, PathBuf};

/// 恢复结果
#[derive(Debug, Default)]
pub struct RecoveryReport {
    /// 已恢复的模块
    pub restored: Vec<String>,
    /// 仍然缺失的模块
    pub missing: Vec<String>,
    /// 跳过的模块（含原因）
    pub skipped: Vec<(String, String)>,
}

/// 执行文件恢复
pub fn run(lib_dir: &Path) -> Result<RecoveryReport> {
    let cfg = crate::config::load(&crate::config_path())?.unwrap_or_default();
    run_with_source(lib_dir, &cfg.recovery.base_url, &cfg.recovery)
}

/// 执行文件恢复（显式给出恢复源，便于测试与特殊场景）
pub fn run_with_source(
    lib_dir: &Path,
    source: &str,
    recovery: &crate::config::RecoveryConfig,
) -> Result<RecoveryReport> {
    let mut report = RecoveryReport::default();

    let (missing_core, present) = manifest::scan_missing(lib_dir);
    if !present.is_empty() {
        out::info(format!(
            "核心模块已就位 {} 个: {}",
            present.len(),
            present.join(", ")
        ));
    }
    if missing_core.is_empty() {
        out::info("所有核心模块都在，无需恢复。");
    } else {
        out::warn(format!(
            "缺失核心模块 {} 个: {}",
            missing_core.len(),
            missing_core.join(", ")
        ));
    }

    // 只恢复核心模块（扩展体系归 1.x，不在本版本的恢复范围内）
    let targets: Vec<String> = missing_core.clone();

    if targets.is_empty() {
        report.missing = missing_core;
        return Ok(report);
    }

    // 恢复源必须来自配置
    let source = source.trim().to_string();
    if source.is_empty() {
        return Err(LpmError::Usage {
            msg: "未配置恢复源，拒绝硬编码 GitHub 直连。".to_string(),
            hint: format!(
                "请在 {} 的 [recovery] 段设置 source = \"<仓库 exes 目录 URL>\"。",
                crate::config_path().display()
            ),
        });
    }

    let manifest_data = manifest::load(lib_dir);
    let version = manifest_data
        .as_ref()
        .map(|m| m.version.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| crate::version().to_string());
    let arch = manifest_data
        .as_ref()
        .map(|m| m.arch.clone())
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| arch_name().to_string());

    for name in &targets {
        match restore_one(
            &source,
            &arch,
            &version,
            name,
            lib_dir,
            manifest_data.as_ref(),
            recovery,
        ) {
            Ok(()) => {
                out::info(format!("已恢复: {name}"));
                report.restored.push(name.clone());
            }
            Err(e) => {
                out::warn(format!("恢复失败 {name}: {e}"));
                report.skipped.push((name.clone(), e.to_string()));
                report.missing.push(name.clone());
            }
        }
    }

    Ok(report)
}

/// 恢复单个模块
fn restore_one(
    source: &str,
    arch: &str,
    version: &str,
    name: &str,
    lib_dir: &Path,
    manifest_data: Option<&Manifest>,
    recovery: &crate::config::RecoveryConfig,
) -> Result<()> {
    let url = format!(
        "{}/{}/{}/{}",
        source.trim_end_matches('/'),
        arch,
        version,
        name
    );
    out::debug(format!("下载地址: {url}"));

    // 目标路径（核心模块直接落在模块目录下）
    let dest: PathBuf = lib_dir.join(name);

    // §7.4 的「原子替换」：临时文件必须与目标同处一个文件系统。
    // /tmp 在多数发行版上是 tmpfs，跨设备 rename 会以 EXDEV 失败，
    // 因此文件恢复场景把临时文件建在目标目录内。
    let dest_dir = dest.parent().ok_or_else(|| LpmError::Io {
        msg: format!("目标路径 {} 没有父目录", dest.display()),
    })?;
    std::fs::create_dir_all(dest_dir).map_err(|e| LpmError::Io {
        msg: format!("创建目录 {} 失败: {e}", dest_dir.display()),
    })?;
    let tmp = crate::exec::TempFile::in_dir(dest_dir, "lpm-fr")?;
    download(&url, &tmp.path, recovery)?;

    // SHA256 校验（§7.4 第 5 条：校验是流程中的强制步骤）
    if recovery.verify_sha256 {
        let expected = manifest_data
            .and_then(|m| m.find(name))
            .map(|f| f.sha256.clone());
        match expected {
            Some(exp) => {
                let actual = crate::sha256::sha256_file(&tmp.path).map_err(|e| LpmError::Io {
                    msg: format!("计算 SHA256 失败: {e}"),
                })?;
                if !actual.eq_ignore_ascii_case(&exp) {
                    return Err(backend_err(
                        format!("SHA256 校验失败（期望 {exp}，实际 {actual}）。"),
                        "文件可能损坏或被篡改，已放弃替换。",
                    ));
                }
                out::debug("SHA256 校验通过。");
            }
            None => {
                // 宪法二：宁可拒绝，不可静默降级 —— 无法校验就不安装
                return Err(backend_err(
                    format!("无法校验 {name}：版本清单里没有它的 SHA256。"),
                    "请用 lpm-manifest 生成 manifest.toml；或显式关闭 [recovery].verify_sha256（不推荐）。",
                ));
            }
        }
    } else {
        out::warn("配置已关闭 SHA256 校验（[recovery].verify_sha256 = false）。");
    }

    // ELF 架构 / ABI 检查
    check_elf(&tmp.path, arch)?;

    // chmod 0755 + 原子替换（同目录 rename）
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&tmp.path, std::fs::Permissions::from_mode(0o755)).map_err(|e| {
        LpmError::Io {
            msg: format!("设置权限失败: {e}"),
        }
    })?;
    std::fs::rename(&tmp.path, &dest).map_err(|e| LpmError::Io {
        msg: format!("替换 {} 失败: {e}", dest.display()),
    })?;
    Ok(())
}

/// 下载（用外部 curl，避免引入 TLS 依赖；源与代理来自配置）
fn download(url: &str, dest: &Path, recovery: &crate::config::RecoveryConfig) -> Result<()> {
    let curl = match crate::detect::which("curl") {
        Some(p) => p,
        None => {
            return Err(LpmError::Backend {
                msg: "未找到 curl，无法下载恢复文件。".to_string(),
                hint: "请安装 curl，或手工把模块放到 /usr/lib/lpm-rs/。".to_string(),
            })
        }
    };
    let mut cmd = std::process::Command::new(curl);
    cmd.arg("-fsSL")
        .arg("--max-time")
        .arg(recovery.timeout_secs.to_string())
        .arg("--output")
        .arg(dest)
        .arg(url);
    if let Some(proxy) = &recovery.proxy {
        if !proxy.is_empty() {
            cmd.arg("--proxy").arg(proxy);
        }
    }
    let status = cmd.status().map_err(|e| LpmError::Io {
        msg: format!("执行 curl 失败: {e}"),
    })?;
    if !status.success() {
        return Err(backend_err(
            format!("下载失败（curl 退出码 {}）。", status.code().unwrap_or(-1)),
            "请检查恢复源地址、网络与代理配置。",
        ));
    }
    Ok(())
}

/// §7.4 ELF 架构 / ABI 检查
pub fn check_elf(path: &Path, arch: &str) -> Result<()> {
    let data = std::fs::read(path).map_err(|e| LpmError::Io {
        msg: format!("读取 {} 失败: {e}", path.display()),
    })?;
    if data.len() < 20 {
        return Err(backend_err(
            "下载的文件不是有效的 ELF（长度过短）。",
            "请检查恢复源。",
        ));
    }
    if &data[0..4] != b"\x7fELF" {
        return Err(backend_err(
            "下载的文件不是有效的 ELF（magic 不匹配）。",
            "请检查恢复源。",
        ));
    }
    let class = data[4]; // 1 = 32bit, 2 = 64bit
    let data_enc = data[5]; // 1 = little endian
    let osabi = data[7];
    let machine = u16::from_le_bytes([data[18], data[19]]);

    let want_machine: u16 = if arch.starts_with("aarch64") {
        183
    } else {
        62 // x86-64
    };
    if machine != want_machine {
        return Err(backend_err(
            format!(
                "ELF 架构不匹配：文件是 machine={machine}，当前系统期望 {want_machine}（{arch}）。"
            ),
            "拒绝安装架构不符的模块。",
        ));
    }
    if class != 2 || data_enc != 1 {
        return Err(backend_err(
            format!("ELF 格式不匹配：class={class} endian={data_enc}，期望 64 位小端。"),
            "拒绝安装格式不符的模块。",
        ));
    }
    // ABI 检查：0 = ELFOSABI_NONE（glibc 常规），3 = ELFOSABI_LINUX（musl / 静态链接常见）
    const ELFOSABI_NONE: u8 = 0;
    const ELFOSABI_LINUX: u8 = 3;
    if osabi != ELFOSABI_NONE && osabi != ELFOSABI_LINUX {
        return Err(backend_err(
            format!(
                "ELF ABI 不匹配：OSABI={osabi}，期望 {ELFOSABI_NONE}（GNU/Linux）或 \
                 {ELFOSABI_LINUX}（Linux）。"
            ),
            "拒绝安装 ABI 不符的模块。",
        ));
    }
    out::debug(format!(
        "ELF 检查通过：64 位小端，machine={machine}，OSABI={osabi}。"
    ));
    Ok(())
}

/// 架构目录名（§7.4 的 `exes/x86_64-gnu/26.1/...`）
pub fn arch_name() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64-gnu"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-gnu"
    } else if cfg!(target_arch = "arm") {
        "arm-gnueabihf"
    } else {
        "unknown"
    }
}
