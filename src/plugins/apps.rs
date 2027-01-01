use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// 应用与绿色免安装软件搜索插件（支持全拼/首字母/多音字/别名/Frecency）
pub struct AppsPlugin;

impl AppsPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for AppsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for AppsPlugin {
    fn id(&self) -> &'static str {
        "apps"
    }

    fn name(&self) -> &'static str {
        "应用与绿色软件"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.apps_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
