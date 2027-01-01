use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// Shell 命令执行插件（`>` 前缀，支持 PowerShell/CMD 与管理员运行）
pub struct ShellPlugin;

impl ShellPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ShellPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ShellPlugin {
    fn id(&self) -> &'static str {
        "shell"
    }

    fn name(&self) -> &'static str {
        "Shell 命令"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.shell_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
