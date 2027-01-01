use crate::config::AppConfig;
use crate::core::model::SearchResult;
use crate::plugins::{Plugin, QueryContext};

/// 纯 Rust 递归下降数学计算器插件（支持 `=` 前缀及自动算式识别）
pub struct CalculatorPlugin;

impl CalculatorPlugin {
    pub fn new() -> Self {
        Self
    }

    /// 对数学表达式求值（供单元测试与插件复用）
    pub fn evaluate(_expr: &str) -> Result<f64, String> {
        Err("未实现".into())
    }
}

impl Default for CalculatorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for CalculatorPlugin {
    fn id(&self) -> &'static str {
        "calculator"
    }

    fn name(&self) -> &'static str {
        "计算器"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.calculator_enabled
    }

    fn query(&self, _ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        Vec::new()
    }
}
