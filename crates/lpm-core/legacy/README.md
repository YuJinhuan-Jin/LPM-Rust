# legacy —— 已从主线剥离的代码

这里的文件**不参与编译**（`crates/lpm-core/src/lib.rs` 没有 `mod` 声明它们），
留作追溯与将来复用的底稿。

| 文件 | 剥离原因 | 复用去处 |
|---|---|---|
| `tui.rs` | §3.1：TUI 从主线彻底剥离，1.x 起由 extra 扩展体系提供（`extra-tui`） | 1.x 的 `lpm-extra` 仓库里的 `extra-tui` |
| `recovery.rs` | §7.4 / §9.1：`-fr` 文件恢复依赖纯 Rust 网络栈（ureq + rustls + webpki-roots）与公开发布渠道，0.x 不具备，随 1.x 的扩展体系一并实现 | 1.x 的 `-fr` 实现（**下载部分必须重写**：底稿里的 `download()` 走外部 `curl`，违反 §9.1「禁止依赖系统 curl/wget」） |
| `recovery_test.rs` | 上面同源；测试里的 `file://` 源依赖 curl 的协议支持，1.x 改用 HTTP 测试服务器 | 1.x 的 `-fr` 集成测试 |

注：TUI 依赖的主线能力（PTY 桥、操作日志）仍留在 `crates/lpm-core/src/`，
因为层 1 的后端执行要用它们。

`recovery.rs` 里**不依赖网络**的部分（清单比对、SHA256 校验、ELF 架构/ABI 检查、
同文件系统临时文件 + 原子重命名）已经证明有效，1.x 可以直接复用；
其中「临时文件必须建在目标目录内」这条尤其要保留 ——
`/tmp` 多为 tmpfs，跨设备 `rename` 必然 EXDEV。
