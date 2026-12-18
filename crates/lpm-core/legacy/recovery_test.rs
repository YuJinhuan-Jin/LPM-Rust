//! §7.4 文件恢复的集成测试
//!
//! 重点回归一个真实踩过的坑：临时文件若建在 `/tmp`（多数发行版上是 tmpfs），
//! 与目标目录（btrfs/ext4）跨设备，`rename` 必然 EXDEV —— “原子替换”无从谈起。
//! 本测试把目标目录放在**与 TMPDIR 不同的文件系统**上，验证恢复仍然成功。

use lpm_core::config::RecoveryConfig;
use lpm_core::manifest;
use std::path::{Path, PathBuf};

fn have_curl() -> bool {
    lpm_core::detect::which("curl").is_some()
}

/// 找一个与 TMPDIR 不同文件系统的目录（用于触发跨设备场景）
fn other_fs_dir() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    let tmp = std::env::temp_dir();
    let cwd_dev = dev_of(&cwd)?;
    let tmp_dev = dev_of(&tmp)?;
    if cwd_dev != tmp_dev {
        Some(cwd)
    } else {
        None
    }
}

fn dev_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|m| m.dev())
}

/// 造一个假的「模块 ELF」：ELF magic + 64 位小端 + x86-64 + OSABI 0
fn fake_elf() -> Vec<u8> {
    let mut data = vec![0u8; 64];
    data[0..4].copy_from_slice(b"\x7fELF");
    data[4] = 2; // 64 位
    data[5] = 1; // 小端
    data[6] = 1; // version
    data[7] = 0; // OSABI = ELFOSABI_NONE
    data[18..20].copy_from_slice(&62u16.to_le_bytes()); // e_machine = x86-64
    data
}

#[test]
fn restore_works_across_filesystems() {
    if !have_curl() {
        eprintln!("跳过：没有 curl");
        return;
    }
    let Some(base) = other_fs_dir() else {
        eprintln!("跳过：找不到与 TMPDIR 不同文件系统的目录");
        return;
    };

    let root = base.join("target/lpm-recovery-test");
    let _ = std::fs::remove_dir_all(&root);
    let lib_dir = root.join("lib");
    let src_dir = root.join("src");
    std::fs::create_dir_all(&lib_dir).unwrap();
    std::fs::create_dir_all(&src_dir).unwrap();

    let version = lpm_core::version();
    let arch = lpm_core::recovery::arch_name();
    let remote = src_dir.join(arch).join(version);
    std::fs::create_dir_all(&remote).unwrap();

    // 放一个「缺失的模块」到源目录
    let module = "lpm-install";
    let payload = fake_elf();
    std::fs::write(remote.join(module), &payload).unwrap();

    // 生成清单（SHA256 必须对得上）
    let sha = lpm_core::sha256::sha256_hex(&payload);
    let manifest_text = format!(
        "version = \"{version}\"\narch = \"{arch}\"\nfile = \"{module} {sha} {}\"\n",
        payload.len()
    );
    std::fs::write(manifest::manifest_path(&lib_dir), &manifest_text).unwrap();

    // 源用 file:// URL（curl 支持），模拟真实下载
    let source = format!("file://{}", src_dir.display());

    // 目标目录与 TMPDIR 跨设备 → 临时文件必须建在目标目录内才能 rename
    let recovery = RecoveryConfig {
        base_url: source.clone(),
        proxy: None,
        timeout_secs: 30,
        verify_sha256: true,
        ..Default::default()
    };
    let report = lpm_core::recovery::run_with_source(&lib_dir, &source, &recovery).unwrap();

    assert!(
        report.restored.iter().any(|m| m == module),
        "模块应被恢复，实际: restored={:?} missing={:?} skipped={:?}",
        report.restored,
        report.missing,
        report.skipped
    );
    let restored = lib_dir.join(module);
    assert!(
        restored.is_file(),
        "恢复后的文件应存在于 {}",
        lib_dir.display()
    );
    // 权限 0755
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&restored).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755, "恢复后的模块应为 0755");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn restore_refuses_when_sha256_missing() {
    if !have_curl() {
        eprintln!("跳过：没有 curl");
        return;
    }
    let base = std::env::temp_dir().join("lpm-recovery-nohash");
    let _ = std::fs::remove_dir_all(&base);
    let lib_dir = base.join("lib");
    let src_dir = base.join("src");
    std::fs::create_dir_all(&lib_dir).unwrap();
    let version = lpm_core::version();
    let arch = lpm_core::recovery::arch_name();
    let remote = src_dir.join(arch).join(version);
    std::fs::create_dir_all(&remote).unwrap();
    std::fs::write(remote.join("lpm-install"), fake_elf()).unwrap();
    // 故意不写清单 → 没有 SHA256 可校验
    let source = format!("file://{}", src_dir.display());

    let report = lpm_core::recovery::run_with_source(
        &lib_dir,
        &source,
        &RecoveryConfig {
            base_url: source.clone(),
            proxy: None,
            timeout_secs: 30,
            verify_sha256: true,
            ..Default::default()
        },
    )
    .unwrap();

    // 宪法二：宁可拒绝，不可静默降级 —— 没有校验依据就不安装
    assert!(
        report.restored.is_empty(),
        "缺少 SHA256 时不应安装任何模块: {:?}",
        report.restored
    );
    assert!(!lib_dir.join("lpm-install").exists());
    let _ = std::fs::remove_dir_all(&base);
}
