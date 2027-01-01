use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// Windows 系统电源与维护命令插件（锁屏/睡眠/休眠/关机/重启/注销/清空回收站/重启资源管理器）
pub struct SystemCmdPlugin;

impl SystemCmdPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for SystemCmdPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SystemCmdPlugin {
    fn id(&self) -> &'static str {
        "system_cmd"
    }

    fn name(&self) -> &'static str {
        "系统命令"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.system_cmd_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
