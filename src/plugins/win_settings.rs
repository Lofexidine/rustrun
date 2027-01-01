use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// Windows `ms-settings:` 系统设置跳转插件（中英文+拼音检索）
pub struct WinSettingsPlugin;

impl WinSettingsPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WinSettingsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for WinSettingsPlugin {
    fn id(&self) -> &'static str {
        "win_settings"
    }

    fn name(&self) -> &'static str {
        "Windows 设置"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.win_settings_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
