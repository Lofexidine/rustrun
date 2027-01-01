use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// 中英文双语单位换算插件（长度/质量/温度/存储/速度/时间/面积/体积）
pub struct UnitConverterPlugin;

impl UnitConverterPlugin {
    pub fn new() -> Self {
        Self
    }

    /// 尝试解析并执行换算，返回 `(结果数值字符串, 完整可读说明)`
    pub fn convert(_input: &str) -> Option<(String, String)> {
        None
    }
}

impl Default for UnitConverterPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for UnitConverterPlugin {
    fn id(&self) -> &'static str {
        "unit_converter"
    }

    fn name(&self) -> &'static str {
        "单位换算"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.unit_converter_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
