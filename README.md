# lpm-rs

> **Linux Packages Manager** —— 包管理器统一翻译层前端（Rust 主线实现）

一套命令，跨发行版。`lpm` 不做包管理，只做**翻译**：把统一的动词翻译成当前发行版
包管理器的原生调用，把原生的错误、警告、交互原样交还给你。

```console
$ lpm install vim
[i] 等价原生命令: zypper install vim
$ lpm search ripgrep
[i] 等价原生命令: pacman -Ss ripgrep
```

| | |
|---|---|
| 语言 / 运行时 | Rust 2021 · GNU libc（`x86_64-unknown-linux-gnu`） |
| 第三方依赖 | 仅 `libc`（终端 / 权限 / 文件锁）；TOML、SHA-256 均为自实现 |
| 已支持后端 | `zypper`（openSUSE 系）、`pacman`（Arch 系） |
| 当前版本 | `rc-0.1.0`（RC / 开发线；正式线用年份版本制 `26.1`） |
| 许可证 | GPL-3.0-only |

---

## 这是什么

- **统一动词层**：`install` / `remove` / `update-system` / `rolling` / `refresh` /
  `info` / `search` / `native`，跨发行版语义一致。
- **翻译而非代理**：真正执行的是发行版自己的包管理器，原生交互（solver 菜单、
  GPG 提示、许可证确认）原样面对用户，lpm 不拦截。
- **显式拒绝而非静默降级**：语义对不上就报错并指路，绝不换个后端凑合。
- **可审计**：需要 root 的操作全程留日志，事后能回看当时到底执行了什么。
- **可拆可换**：主程序只做解析与分发，真正的包管理动作在独立的模块 ELF 里。

## 不是什么

- **不是包管理器**：不维护软件源、不做依赖求解、不做版本仲裁。
- **不改变发行版的自动化边界**：`lpm` 的自动化程度 = 发行版官方的自动化程度。
  发行版该问的要问，该拦的要拦，lpm 不替你按下确认键（除非你显式 `--yes`）。
- **当前不含**：TUI、扩展体系（extra）、文件恢复（`-fr`）—— 三者都归 1.x。

## 四条宪法

1. **简化但不遮蔽** —— 出错时给出等价原生命令，不让你猜。
2. **宁可拒绝，不可静默降级** —— 语义不匹配一律教育式拒绝（报错 + 指路）。
3. **删除 / 系统级操作默认保守** —— 危险动作要显式旗标。
4. **翻译包管理动词，不翻译系统管理哲学**。

---

## 实现情况

对齐《lpm-rs 项目规格书（纯 Rust 主线）》(2026-12-18) 的 0.x 范围。

### 已实现

| 项 | 状态 |
|---|---|
| zypper 后端（openSUSE Leap / Tumbleweed / SLES） | ✅ |
| pacman 后端（Arch / CachyOS / EndeavourOS / Manjaro） | ✅ |
| `--backend` / `--choose` 后端裁决链 | ✅ 优先级：`--backend` > `--choose` > 环境变量/配置记忆 > **`/etc/os-release` 映射** > 单/多后端探测 |
| `--dry-run` 依赖可解性预览 | ✅ |
| `--yes/-y` 映射后端非交互参数 | ✅ zypper `-y` / pacman `--noconfirm` |
| 权限矩阵（非 root 拦截） | ✅ 需要 root 的命令返回 `E_ROOT_REQUIRED` |
| 配置文件生成 / 白名单校验 / `.packsave` 交接 | ✅ |
| 操作日志 `/var/lpm/log/` | ✅ 只覆盖需要 root 的操作 |
| 动态帮助与退出码表 | ✅ `--help` / `--version` / `--help-codes` |
| llpm 顶层入口（`rdf` / `ib` / `dino`） | ✅ 已按 §3.1 移除 |
| RPM 打包（openSUSE 系） | ✅ `lpm-rs-rc.spec` |

### 未实现（后续版本）

| 项 | 归属 | 说明 |
|---|---|---|
| apt / dnf5 / nix / apk 后端 | 后续 | 相关发行版当前按 `E_UNSUPPORTED_SYSTEM` 拒绝，不静默换后端 |
| TUI | 1.x | 已从主线剥离，1.x 由 extra 扩展体系提供（`extra-tui`） |
| extra 扩展体系（`lpm-extra` / `lpm-extra-help` / 扩展安装 / `[config].extra` 门控） | 1.x | 0.x 不含 `[config].extra` 字段 |
| `-fr` 文件恢复 | 1.x | 依赖纯 Rust 网络栈（`ureq + rustls`），0.x 不引入 TLS 依赖 |
| 动态 HELP 模块化（`lpm-extra-help` 实时扫描） | 1.x | 当前由主程序内置生成 |
| PKGBUILD / OBS / CI | 后续 | 当前只提供 rpm |

### 验收状态（规格书 §12）

| # | 验收项 | 状态 |
|---|---|---|
| 1 | `cargo clippy -- -D warnings` 与 `cargo test` 通过 | ✅ 零告警；58 单元测试全绿 |
| 2 | `--help` / `--version` / `--help-codes` 正确；主线不含 `tui` / `cww` / `llpm` | ✅ 三者均已移出主线 |
| 3 | `--yes/-y` 直接映射后端非交互参数；普通操作不再有 lpm 自身二次确认 | ✅ |
| 4 | `[config].extra` 门控与扩展分发 | ⛔ 1.x |
| 5 | `lpm-extra-help` 实时扫描、坏 manifest 不拖垮帮助 | ⛔ 1.x |
| 6 | 权限矩阵：非 root 受限命令返回 `E_ROOT_REQUIRED` | ✅ |
| 7 | 配置初始化、白名单校验、不受支持系统提示、`.packsave` 交接 | ✅ |
| 8 | 探测：`/etc/os-release` 优先于 `command -v`；CachyOS → pacman/rolling；NixOS → `dynamic` | ✅ |
| 9 | 后端语义：zypper `rm` 带 `-R`；pacman `rm` 用 `-R` 不用 `-Rs`；`--yes` 映射 | ✅ |
| 10 | 主线无 TUI 模块 | ✅ `lpm tui` → `E_NOT_IMPLEMENTED`（退出码 12） |
| 11 | `-fr` 与 `lpm-extra` 复用 `ureq + rustls`，不依赖外部 curl/wget | ⛔ 1.x |
| 12 | Tumbleweed 与老 glibc 环境均可构建 | ⚠️ Tumbleweed ✅；老 glibc（Ubuntu 20.04）未验证 |

需要真实 root 会话与真实 pacman / Fedora / NixOS 机器的验收项尚未覆盖。

---

## 安装

### RPM（openSUSE 系）

```bash
sudo rpm -Uvh lpm-rs-rc-<版本>.x86_64.rpm
```

| 项 | 说明 |
|---|---|
| 包名 / 版本 | `lpm-rs-rc` `0.1.0~<短哈希>`（rpm 的 version 不允许 `-`，预发布用 `~`） |
| 互斥 | 与正式版 `lpm-rs`、Shell 版 `lpm` 三者互斥（都抢 `/usr/bin/lpm`），装前先卸旧版 |
| 提供文件 | `/usr/bin/lpm`、`/usr/bin/lpm-rs-rc`、`/usr/lib/lpm-rs-rc/lpm-*`、`manifest.toml` |
| 配置 | `/etc/lpm.d/` 目录由包提供；`config.toml` 是 **%ghost**，实体由程序首次 root 启动生成 |
| 日志 | `/var/lpm/log/`（`0700`）由包提供 |

卸载时 `config.toml` 会存为 `config.toml.packsave`，重装自动恢复；彻底清理需手动
`sudo rm -rf /etc/lpm.d`。

### 从源码编译

需要 Rust 1.70+ 与 GNU libc 环境（openSUSE / Arch / Debian 系均可）。

```bash
git clone https://github.com/YuJinhuan-Jin/LPM-Rust.git
cd LPM-Rust

cargo build --release          # 产物在 target/release/
cargo test                     # 58 个单元测试
cargo clippy --all-targets     # 0 告警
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

> 上面的路径是**正式版**命名。RC / 开发线用独立目录隔离：`/usr/lib/lpm-rs-rc` +
> `/usr/bin/lpm-rs-rc`（与正式版互斥，可同时存在于构建机）。
>
> 主程序按**绝对路径**调用模块 ELF（`/usr/lib/lpm-rs/lpm-<command>`），不查 PATH；
> 模块缺失时报 `E_MODULE_MISSING`，不会退化成「未知命令」。

---

## 使用

### 命令

| 命令 | 别名 | 说明 | 需要 root |
|---|---|---|---|
| `install` | `in` | 安装软件包（支持空格分隔多包） | ✅ |
| `remove` | `rm` | 仅卸载指定包，**不**连带清理依赖 | ✅ |
| `update-system` | `up` | 固定发行版的同版本更新 | ✅ |
| `rolling` | `rol` | 滚动发行版的全量更新 | ✅ |
| `refresh` | `ref` | 刷新仓库元数据 | ✅ |
| `info` | `inf` | 查询软件包详情 | — |
| `search` | `se` | 搜索软件包 | ✅ |
| `native` | — | 透传槽：原样转发给当前后端 | ✅ |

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
| `-c, --choose` | 强制弹出后端选择菜单；非 TTY 下直接硬错误 |
| `--dry-run` | 只预览依赖可解性（**不**承诺完整文件冲突检测） |
| `-y, --yes` | **直接映射为后端非交互参数**（zypper `-y` / pacman `--noconfirm`），不再叠加 lpm 自身的二次确认 |
| `--color` / `--no-color` | 颜色输出控制 |
| `--verbose` | 调试信息（配置来源、探测结果、实际构造的命令） |
| `-h, --help` / `--help-codes` / `-v, --version` | 帮助 / 退出码表 / 版本 |

### 语义矩阵

| lpm | zypper | pacman |
|---|---|---|
| `install X` | `zypper in X` | `pacman -S X` |
| `remove X` | `zypper rm -R X` | `pacman -R X` |
| `search X` | `zypper se X` | `pacman -Ss X` |
| `info X` | `zypper info X` | `pacman -Si X` |
| `up`（fixed 模型） | `zypper up` | —（pacman 是滚动模型） |
| `rol`（rolling 模型） | `zypper dup` | `pacman -Syu` |
| `rol -u` | `zypper dup`（Leap 改好源之后） | 等价常规滚动更新 |
| `refresh` | `zypper ref` | `pacman -Sy`（+ partial upgrade 强警告） |
| `native <args>` | `zypper <args>` | `pacman <args>` |

几条硬约束（均有单元测试覆盖）：

- `zypper rm` **必须**带 `-R`（`--no-force-resolution`）——默认的 force-resolution 会连带
  删除依赖断裂的包，与「只删指定包」的承诺相悖。
- `pacman rm` **不用** `-Rs`——孤儿依赖留给将来的清理动作。
- `--yes` 只映射后端自己的非交互旗标，**不会**替你绕过发行版的安全确认流程。

### 退出码

`lpm --help-codes` 可随时查看完整表格。

| 码 | 值 | 含义 |
|---|---|---|
| `EX_OK` | 0 | 成功 |
| `EX_ERROR` | 1 | 一般错误（含用户取消操作） |
| `EX_USAGE` | 2 | 用法错误 / 互斥旗标 / 未知命令 |
| `EX_NOT_FOUND` | 3 | 包不存在 |
| `EX_PARTIAL` | 4 | 部分完成（仓库跳过等） |
| `EX_INTERRUPTED` | 130 | 用户中断 |

lpm-rs 专属错误码使用独立区段 `10..=13`，避免与上表撞号：
`E_ROOT_REQUIRED`(10)、`E_MODULE_MISSING`(11)、`E_NOT_IMPLEMENTED`(12)、
`E_UNSUPPORTED_SYSTEM`(13)。

### 配置文件

`/etc/lpm.d/config.toml` 由程序在**第一次 root 启动**时生成（包管理器不创建文件本体）。

```toml
config_version = 1

[config]
os = "opensuse-tumbleweed"   # 发行版 ID
pac-man = "zypper"           # 后端记忆
model = "rolling"            # fixed / rolling / dynamic；可手动覆盖
root = true                  # true: Polkit 图形化提权；false: sudo / 直接要求 root

[recovery]                   # 1.x 的 `-fr` 文件恢复用；0.x 暂不生效
base_url = ""                # 恢复源 base URL；空 = 拒绝恢复
manifest_url = ""            # 版本清单 URL（空 = 从 base_url 派生）
mirror_prefix = ""           # 镜像前缀（空 = 直接用 base_url）
proxy = ""                   # 代理
timeout_secs = 30
low_speed_limit = 1024       # 低速保护阈值（字节/秒）
low_speed_time_secs = 30
retry = 2
max_redirects = 5
verify_sha256 = true
```

写入采用 `flock` 串行化 + 临时文件 + 原子 `mv`。
`.packsave` 交接：`config.toml` 缺失而 `config.toml.packsave` 存在时自动恢复。

**`model` 可手动覆盖**：配置里的 `model` 优先于探测结果，但与发行版默认模型冲突时会明确
警告 —— 例如 Tumbleweed 配 `fixed`（可能误跑 `up`）、Leap 配 `rolling`（可能误跑 `rol`）。

### 操作日志

需要 root 的操作全程留档，便于事后回看：

```text
/var/lpm/log/
├── update-system-20261215-215309.log
├── rolling-20261215-220145.log
└── refresh-20261215-221003.log
```

| 项 | 说明 |
|---|---|
| 目录 | `/var/lpm/log/`（`0700`）；开发 / 自测可用 `LPM_LOG_DIR` 覆盖 |
| 哪些操作写 | **仅需要 root 的操作**：`install` / `remove` / `update-system` / `rolling` / `refresh` / `search` / `native` |
| 为什么不写 `info` | `info` 不需要 root，而该目录要 root 才能写 —— 给免提权的操作写日志只会平白多一次权限失败 |
| 文件名 | `<命令>-<YYYYmmdd-HHMMSS>.log`，同秒重名自动加序号 |
| 权限 | 文件 `0600`；目录不可写时降级为提示，操作照常执行 |
| 内容 | 头部记录命令 / 等价原生命令 / 后端 / 系统 / 模型 / 运行用户；正文是后端完整输出（已剥掉 ANSI 与 `\r`）；尾部记录退出码与耗时 |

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
├── lpm-refresh lpm-info    lpm-search           lpm-native
└── manifest.toml                          # 版本清单（模块 SHA256）
```

主程序只做：CLI 解析、读取配置、权限检查、动态帮助、任务分发（Unix `exec`）。
真正的包管理动作一律在模块 ELF 中完成。

### 模块协议

主程序用 `exec` 替换自身进程，把上下文通过环境变量交给模块：

| 变量 | 含义 |
|---|---|
| `LPM_BACKEND` | 已裁决的后端（`zypper` / `pacman`） |
| `LPM_MODEL` | `fixed` / `rolling` / `dynamic` |
| `LPM_DISTRO_ID` / `LPM_OS_PRETTY_NAME` | 发行版画像 |
| `LPM_SYSTEM_VARIANT` | `standard` / `transactional` |
| `LPM_DRY_RUN` / `LPM_YES` / `LPM_VERBOSE` / `LPM_COLOR` | 旗标 |
| `LPM_CONFIG` / `LPM_LIB_DIR` | 路径 |

模块的 argv 就是命令参数本身；`lpm-native` **不做任何旗标解析**，保证
`lpm native -Syu` 原样转发。

### 执行分层

| 层 | 场景 | 机制 |
|---|---|---|
| 层 1 | 交互操作（install / remove / up / rol） | 前台直 exec + PTY 桥，原生 UI 面对真终端，输出同时留档 |
| 层 2 | 查询操作（search / info） | 单向管道 + 退出码判定 |
| 层 3 | 失败后处理 | 事后解析 stderr / 日志（进程已退出，无死锁） |

> 层 1 走 PTY 桥而不是把 stdout 换成管道：zypper 的 solver 菜单、GPG 与许可证提示
> 需要真终端才会出现。PTY 打不开时自动回退到直连执行，绝不因为留档失败而挡住操作本身。

---

## 开发

```bash
cargo build --release
cargo test                      # 58 个单元测试
cargo clippy --all-targets      # 0 告警
cargo fmt --check
```

开发模式下可用环境变量覆盖路径，不必装到 `/usr`：

| 环境变量 | 作用 | 默认 |
|---|---|---|
| `LPM_LIB_DIR` | 模块安装目录 | `/usr/lib/lpm-rs` |
| `LPM_CONFIG` | 配置文件路径 | `/etc/lpm.d/config.toml` |
| `LPM_LOG_DIR` | 日志目录 | `/var/lpm/log` |
| `LPM_BACKEND` | 强制后端 | 自动探测 |

打包（openSUSE 系）：

```bash
cd ~/workspaces/pack
./build-rpm-rs.sh               # 默认源码目录 ../lpm-rs/RC
```

产物 `lpm-rs-rc-0.1.0~<短哈希>-1.x86_64.rpm`。短哈希 = 参与构建的源文件内容
SHA256 前 8 位（项目不在 git 版本控制下，故不用 commit hash），编译期注入到
`lpm --version --verbose` 的 `build id`。

## 路线图

- **0.x（当前）**：主线瘦身 + 语义对齐 —— 双后端、权限矩阵、配置换代、
  `--yes` 语义反转、os-release 优先的探测链、操作日志。
- **1.x**：extra 扩展体系 —— `lpm-extra` / `lpm-extra-help`、扩展安装与
  `[config].extra` 门控、`extra-tui` 扩展、`-fr` 文件恢复（纯 Rust 网络栈
  `ureq + rustls(ring) + webpki-roots + sha2`）。
- **后续**：apt / dnf5 / nix / apk 后端。

## 参与贡献

欢迎提 issue 与 PR。改动前请先跑一遍 `cargo test` 与 `cargo clippy --all-targets`
（要求零告警），并保持现有约定：

- 不引入 `sh -c` 拼接；非测试代码不使用 `unwrap()`
- 新增依赖前先想清楚 —— 目前只依赖 `libc`，TOML / SHA-256 都是自实现
- 语义不匹配时**拒绝并指路**，不要静默降级
- 退出码与错误码是对外契约，改动要同步 `lpm --help-codes` 与 README

## 许可证

**GPL-3.0-only** —— 仓库 `LICENSE`、`Cargo.toml`、RPM spec 的 `License:` 与本文件
四处一致。
