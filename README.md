# lpm-rs

> **Linux Packages Manager** —— 包管理器统一翻译层前端（Rust 主线实现）

一套命令，跨发行版。`lpm` 不做包管理，只做**翻译**：把统一的动词翻译成当前发行版的包管理器原生调用，把原生的错误、警告与交互原样交还给你。

```console
$ lpm install vim
[i] 等价原生命令: zypper install vim

$ lpm search ripgrep
[i] 等价原生命令: pacman -Ss ripgrep
```

| | |
|---|---|
| 语言 / 运行时 | Rust 2021 · GNU libc（`x86_64-unknown-linux-gnu`） |
| 第三方依赖 | 仅 `libc`（终端 / 权限 / 文件锁）；TOML 解析、SHA-256 均为自实现 |
| 当前支持后端 | `zypper`（openSUSE 系）、`pacman`（Arch 系） |
| 当前版本 | `rc-0.1.0`（RC 开发线；正式版本采用年份版本制） |
| 许可证 | GPL-3.0-only |

---

## 项目定位

- **统一动词层**：`install` / `remove` / `update-system` / `rolling` / `refresh` / `info` / `search` / `native`，跨发行版语义一致。
- **翻译而非接管**：真正执行的是发行版自己的包管理器，原生交互（solver 菜单、GPG 提示、许可证确认）直接面对用户，lpm 不拦截。
- **显式拒绝而非静默降级**：语义不匹配就报错并指路，不换个后端凑合。
- **可审计**：需要 root 的操作全程留日志，事后能回看执行了什么。
- **模块化**：主程序只负责解析、权限、配置与分发，真正的包管理动作在独立模块 ELF 中完成。

### 不是什么

- 不是包管理器：不维护软件源、不做依赖求解、不做版本仲裁。
- 不改变发行版的自动化边界：该问的要问，该拦的要拦；只有显式 `--yes` 才传递后端非交互参数。
- 当前 0.x 阶段不包含：TUI、extra 扩展体系、`-fr` 文件恢复；这些安排在后续版本。

### 基本原则

1. 简化但不遮蔽：出错时给出等价原生命令，不让你猜。
2. 宁可拒绝，不可静默降级：语义不匹配一律报错 + 指路。
3. 删除与系统级操作默认保守，危险动作需要显式参数。
4. 翻译包管理动词，不翻译系统管理哲学。

---

## 当前实现状态（0.x）

### 已实现

- `zypper` 后端（openSUSE Leap / Tumbleweed / SLES）
- `pacman` 后端（Arch / CachyOS / EndeavourOS / Manjaro）
- 后端裁决链：`--backend` > `--choose` > 环境变量 / 配置记忆 > `/etc/os-release` 映射 > 单/多后端探测
- `--dry-run` 依赖可解性预览
- `--yes` / `-y` 映射后端非交互参数（zypper `-y` / pacman `--noconfirm`）
- 权限矩阵：非 root 调用受限命令返回 `E_ROOT_REQUIRED`
- 配置文件初始化、白名单校验、`.packsave` 交接
- 需要 root 的操作日志：`/var/lpm/log/`
- 动态帮助、退出码表：`--help` / `--version` / `--help-codes`
- RPM 打包（openSUSE 系）

### 暂未支持

- `apt` / `dnf5` / `nix` / `apk` 后端（相关发行版当前按 `E_UNSUPPORTED_SYSTEM` 拒绝，不静默换后端）
- TUI（后续由扩展体系提供）
- extra 扩展体系与动态帮助模块
- `-fr` 文件恢复（后续引入纯 Rust 网络栈）

---

## 开发计划

### 0.x（当前开发线）

- 收口 `zypper` 与 `pacman` 双后端语义与退出码映射
- 完成权限矩阵、配置生成与 `.packsave` 交接、探测优先级链
- 操作日志与 PTY 透明桥稳定化
- 完成 Arch / CachyOS 真机兼容性验证
- 完善 RPM 打包与自动构建流程

### 1.x（扩展与恢复体系）

- 引入 `extra` 扩展体系：
  - `lpm extra` 管理子命令：`help` / `install|in` / `remove|rm` / `info|if` / `list|ls` / `list-online|lo`
  - 扩展直接暴露为顶层命令，无需 `lpm extra run` 前缀
  - `lpm-extra-help` 实时扫描已安装扩展并生成动态帮助
  - `[config].extra` 门控开关
- 独立扩展仓库 `lpm-extra` 与制品/恢复仓 `LPM-bin`
- TUI 作为独立扩展 `extra-tui` 发布，不再内置主程序
- 实现 `-fr / --file-recovery`：
  - 纯 Rust 网络栈（`ureq + rustls(ring) + webpki-roots + sha2`）
  - 可配置 `base_url` / `manifest_url` / `mirror_prefix` / `proxy`
  - SHA-256、ELF 魔数与架构检查、同文件系统临时文件、原子替换
- 将 `rdf` 等高风险/跨版本功能迁入扩展体系

### 后续版本

- 补齐 `apt` / `dnf5` / `nix` / `apk` 后端
- 发行版独占扩展：`extra-zypper`、`extra-pacman`、`extra-dnf5`、`extra-rdf`
- 多线程下载扩展 `extra-dl`（独立扩展，不绑定核心下载逻辑）
- PKGBUILD、OBS 自动构建与 CI
- 老 glibc 环境（如 Ubuntu 20.04）构建验证与兼容性测试

---

## 安装

### RPM（openSUSE 系）

```bash
sudo rpm -Uvh lpm-rs-rc-<版本>.x86_64.rpm
```

| 项 | 说明 |
|---|---|
| 包名 / 版本 | `lpm-rs-rc`，RPM 版本中预发布段使用 `~`（例如 `0.1.0~<build>`） |
| 互斥 | 与正式版 `lpm-rs`、Shell 版 `lpm` 互斥（都提供 `/usr/bin/lpm`），安装前先卸载旧版 |
| 文件 | `/usr/bin/lpm`、`/usr/bin/lpm-rs-rc`、`/usr/lib/lpm-rs-rc/lpm-*`、`manifest.toml` |
| 配置 | `/etc/lpm.d/` 目录由包提供；`config.toml` 为 `%ghost`，由程序首次 root 启动时生成 |
| 日志 | `/var/lpm/log/`（`0700`）由包提供 |

卸载时 `config.toml` 会保存为 `config.toml.packsave`，重装自动恢复；彻底清理需手动执行：

```bash
sudo rm -rf /etc/lpm.d
```

### 从源码编译

需要 Rust 1.70+ 与 GNU libc 环境。

```bash
git clone https://github.com/YuJinhuan-Jin/LPM-Rust.git
cd LPM-Rust

cargo build --release
cargo test
cargo clippy --all-targets
```

手动安装：

```bash
sudo install -Dm755 target/release/lpm        /usr/bin/lpm
sudo install -Dm755 target/release/lpm-rs     /usr/bin/lpm-rs
sudo install -d /usr/lib/lpm-rs
for m in install remove update-system rolling refresh info search native manifest; do
    sudo install -m755 "target/release/lpm-$m" /usr/lib/lpm-rs/
done
sudo install -d -m 700 /var/lpm/log
```

> RC / 开发线使用独立目录隔离：`/usr/lib/lpm-rs-rc` + `/usr/bin/lpm-rs-rc`，与正式版互斥。
>
> 主程序按绝对路径调用模块 ELF（`/usr/lib/lpm-rs/lpm-<command>`），不查 `PATH`；模块缺失时返回 `E_MODULE_MISSING`。

---

## 使用

### 命令

| 命令 | 别名 | 说明 | 需要 root |
|---|---|---|---|
| `install` | `in` | 安装软件包（支持空格分隔多包） | 是 |
| `remove` | `rm` | 仅卸载指定包，不连带清理依赖 | 是 |
| `update-system` | `up` | 固定发行版同版本更新 | 是 |
| `rolling` | `rol` | 滚动发行版全量更新 | 是 |
| `refresh` | `ref` | 刷新仓库元数据 | 是 |
| `info` | `inf` | 查询软件包详情 | 否 |
| `search` | `se` | 搜索软件包 | 是 |
| `native` | — | 透传槽：原样转发给当前后端 | 是 |

```console
$ lpm install vim neovim        # 多包
$ lpm remove vim                # 只删 vim，不动依赖
$ lpm info bash                 # 免 root
$ lpm native -Syu               # 原样转发，不解析任何旗标
```

### 全局参数

```text
lpm [--backend <name>] [--choose|-c] [--dry-run] [--yes|-y] <command> [args...]
```

| 参数 | 说明 |
|---|---|
| `--backend <name>` | 强制指定后端（`zypper` / `pacman`），与 `--choose` 互斥 |
| `-c, --choose` | 强制弹后端选择菜单；非 TTY 下直接报错 |
| `--dry-run` | 只预览依赖可解性（不承诺完整文件冲突检测） |
| `-y, --yes` | 映射为后端非交互参数（zypper `-y` / pacman `--noconfirm`） |
| `--color` / `--no-color` | 颜色输出控制 |
| `--verbose` | 输出调试信息（配置来源、探测结果、实际构造的命令） |
| `-h, --help` / `--help-codes` / `-v, --version` | 帮助 / 退出码表 / 版本 |

### 语义矩阵

| lpm | zypper | pacman |
|---|---|---|
| `install X` | `zypper in X` | `pacman -S X` |
| `remove X` | `zypper rm -R X` | `pacman -R X` |
| `search X` | `zypper se X` | `pacman -Ss X` |
| `info X` | `zypper info X` | `pacman -Si X` |
| `up`（fixed 模型） | `zypper up` | 不支持（滚动模型） |
| `rol`（rolling 模型） | `zypper dup` | `pacman -Syu` |
| `rol -u` | `zypper dup`（Leap 改好源后） | 等价常规滚动更新 |
| `refresh` | `zypper ref` | `pacman -Sy`（附带 partial upgrade 警告） |
| `native <args>` | `zypper <args>` | `pacman <args>` |

几条硬约束：

- `zypper rm` 必须带 `-R`（`--no-force-resolution`），避免默认 force-resolution 连带删除依赖断裂的包。
- `pacman rm` 使用 `-R` 而非 `-Rs`，孤儿依赖留给后续清理动作。
- `--yes` 只映射后端自己的非交互参数，不绕过发行版的安全确认流程。

### 退出码

完整表格可通过 `lpm --help-codes` 查看。

| 码 | 值 | 含义 |
|---|---|---|
| `EX_OK` | 0 | 成功 |
| `EX_ERROR` | 1 | 一般错误（含用户取消） |
| `EX_USAGE` | 2 | 用法错误 / 互斥旗标 / 未知命令 |
| `EX_NOT_FOUND` | 3 | 包不存在 |
| `EX_PARTIAL` | 4 | 部分完成 |
| `EX_INTERRUPTED` | 130 | 用户中断 |

lpm-rs 专属错误码使用 `10..=13`：

- `E_ROOT_REQUIRED` (10)
- `E_MODULE_MISSING` (11)
- `E_NOT_IMPLEMENTED` (12)
- `E_UNSUPPORTED_SYSTEM` (13)

### 配置文件

`/etc/lpm.d/config.toml` 由程序在首次 root 启动时生成：

```toml
config_version = 1

[config]
os = "opensuse-tumbleweed"   # 发行版 ID
pac-man = "zypper"           # 后端记忆
model = "rolling"            # fixed / rolling / dynamic；可手动覆盖
root = true                  # true: Polkit 图形化提权；false: sudo / 直接要求 root

[recovery]                   # 预留给后续 -fr 文件恢复
base_url = ""
manifest_url = ""
mirror_prefix = ""
proxy = ""
timeout_secs = 30
low_speed_limit = 1024
low_speed_time_secs = 30
retry = 2
max_redirects = 5
verify_sha256 = true
```

写入采用 `flock` 串行化 + 临时文件 + 原子 `mv`。

`.packsave` 交接：`config.toml` 缺失而 `config.toml.packsave` 存在时自动恢复。

`model` 可手动覆盖：配置值优先于探测结果，但与发行版默认模型冲突时会输出明确警告，避免误跑 `up` / `rol`。

### 操作日志

需要 root 的操作全程留档：

```text
/var/lpm/log/
├── update-system-20261215-215309.log
├── rolling-20261215-220145.log
└── refresh-20261215-221003.log
```

| 项 | 说明 |
|---|---|
| 目录 | `/var/lpm/log/`（`0700`）；开发/自测可用 `LPM_LOG_DIR` 覆盖 |
| 记录范围 | 仅需要 root 的操作：`install` / `remove` / `update-system` / `rolling` / `refresh` / `search` / `native` |
| 文件名 | `<命令>-<YYYYmmdd-HHMMSS>.log`，同秒重名自动加序号 |
| 权限 | 文件 `0600`；目录不可写时降级为提示，不影响操作执行 |
| 内容 | 头部记录命令、等价原生命令、后端、系统、模型、用户；正文为后端输出（剥离 ANSI 与 `\r`）；尾部记录退出码与耗时 |

```text
# lpm-rs 操作日志
# 命令: update-system
# 等价原生命令: zypper up
# 后端: zypper
# 系统: openSUSE Leap (opensuse-leap)
# 模型: fixed
# 开始时间: 2026-12-15 21:53:09
# 运行用户: root (uid=0)
------------------------------------------------------------
...后端输出原文...
------------------------------------------------------------
# 结束时间: 2026-12-15 21:53:09
# 退出码: 0
# 耗时: 4.12 秒
```

---

## 架构

### 源码树

```text
LPM-Rust/
├── crates/
│   ├── lpm-core/      # 共享库：探测层 / 执行层 / 语义矩阵 / 后端 / 日志 / PTY
│   ├── lpm/           # 主程序：lpm 与 lpm-rs 两个可执行文件
│   ├── lpm-modules/   # 8 个功能模块 ELF（每个核心动词一个）
│   └── lpm-tools/     # lpm-manifest：生成版本清单 manifest.toml
├── Cargo.toml
└── LICENSE
```

### 运行时布局

```text
/usr/bin/lpm                              # 主程序
/usr/lib/lpm-rs/
├── lpm-install  lpm-remove  lpm-update-system  lpm-rolling
├── lpm-refresh  lpm-info    lpm-search         lpm-native
└── manifest.toml                         # 版本清单（模块 SHA256）
```

主程序只负责：CLI 解析、读取配置、权限检查、动态帮助、任务分发（Unix `exec`）。实际包管理动作由模块 ELF 完成。

### 模块协议

主程序通过 `exec` 替换进程，并用环境变量向模块传递上下文：

| 变量 | 含义 |
|---|---|
| `LPM_BACKEND` | 已裁决后端（`zypper` / `pacman`） |
| `LPM_MODEL` | `fixed` / `rolling` / `dynamic` |
| `LPM_DISTRO_ID` / `LPM_OS_PRETTY_NAME` | 发行版画像 |
| `LPM_SYSTEM_VARIANT` | `standard` / `transactional` |
| `LPM_DRY_RUN` / `LPM_YES` / `LPM_VERBOSE` / `LPM_COLOR` | 旗标 |
| `LPM_CONFIG` / `LPM_LIB_DIR` | 路径 |

模块 `argv` 即命令参数本身；`lpm-native` 不解析任何旗标，保证 `lpm native -Syu` 原样转发。

### 执行分层

| 层 | 场景 | 机制 |
|---|---|---|
| 层 1 | 交互操作（install / remove / up / rol） | 前台直 exec + PTY 桥，原生 UI 面对真终端，输出同步留档 |
| 层 2 | 查询操作（search / info） | 单向管道 + 退出码判定 |
| 层 3 | 失败后处理 | 事后解析 stderr / 日志（进程已退出，无死锁） |

> 层 1 使用 PTY 桥而非直接管道：zypper 的 solver 菜单、GPG 与许可证提示需要真终端才会出现。PTY 不可用时自动回退到直连执行，不会因为留档失败而阻塞操作。

---

## 开发

```bash
cargo build --release
cargo test
cargo clippy --all-targets
cargo fmt --check
```

开发模式可用环境变量覆盖路径，无需安装到 `/usr`：

| 环境变量 | 作用 | 默认 |
|---|---|---|
| `LPM_LIB_DIR` | 模块安装目录 | `/usr/lib/lpm-rs` |
| `LPM_CONFIG` | 配置文件路径 | `/etc/lpm.d/config.toml` |
| `LPM_LOG_DIR` | 日志目录 | `/var/lpm/log` |
| `LPM_BACKEND` | 强制后端 | 自动探测 |

## 参与贡献

欢迎提 issue 与 PR。改动前请运行：

```bash
cargo test
cargo clippy --all-targets
```

并保持以下约定：

- 不引入 `sh -c` 拼接；非测试代码不使用 `unwrap()`
- 控制依赖面：当前仅依赖 `libc`，TOML / SHA-256 均为自实现
- 语义不匹配时拒绝并指路，不静默降级
- 退出码与错误码是对外契约，改动需同步 `lpm --help-codes` 与本文件

## 许可证

**GPL-3.0-only** —— 仓库 `LICENSE`、`Cargo.toml`、RPM spec 的 `License:` 与本文件保持一致。
