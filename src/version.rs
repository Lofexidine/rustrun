//! 编译期注入的版本信息。

/// 构建时由 `build.rs` 从 git tag 解析并注入，例如 `v0.2.0`、`v0.2.0-1-gabc1234`。
pub const VERSION: &str = env!("RUST_RUN_VERSION");
