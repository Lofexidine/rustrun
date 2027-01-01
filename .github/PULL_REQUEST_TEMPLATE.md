## 改动说明
<!-- 简述本次 PR 解决的问题或新增的功能 -->

## 自检清单
- [ ] 已运行 `cargo test -- --test-threads=1` 且全部通过
- [ ] 已运行 `cargo clippy --all-targets` 无新增严重警告
- [ ] 未引入重型运行时依赖，后台常驻内存仍符合 10–30 MB 目标
- [ ] 若新增配置字段，已添加 `#[serde(default)]` 保证兼容旧版 `config.toml`
