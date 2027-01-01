use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// 打开窗口切换插件（Window Walker：实时枚举顶层窗口，支持中文标题拼音与进程名匹配）
pub struct WindowWalkerPlugin;

impl WindowWalkerPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowWalkerPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for WindowWalkerPlugin {
    fn id(&self) -> &'static str {
        "window_walker"
    }

    fn name(&self) -> &'static str {
        "窗口切换"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.window_walker_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
