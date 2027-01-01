use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// 网页搜索引擎、自定义快捷网址与直达 URL 插件
pub struct WebSearchPlugin;

impl WebSearchPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WebSearchPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for WebSearchPlugin {
    fn id(&self) -> &'static str {
        "web_search"
    }

    fn name(&self) -> &'static str {
        "网页搜索与快捷网址"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.web_search_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
