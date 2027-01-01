pub mod apps;
pub mod calculator;
pub mod everything;
pub mod shell;
pub mod system_cmd;
pub mod unit_converter;
pub mod web_search;
pub mod win_settings;
pub mod window_walker;

use crate::config::AppConfig;
use crate::core::frecency::FrecencyStore;
use crate::core::model::SearchResult;
use crate::indexer::AppCatalog;

/// 单次同步插件查询上下文
pub struct QueryContext<'a> {
    /// 用户原始输入字符串
    pub raw: &'a str,
    /// 去除首尾空白的输入字符串
    pub trimmed: &'a str,
    /// 当前生效配置
    pub config: &'a AppConfig,
    /// 内存态应用与绿色软件索引
    pub catalog: &'a AppCatalog,
    /// Frecency 历史频次表
    pub frecency: &'a FrecencyStore,
}

/// 所有本地同步插件实现的统一契约
pub trait Plugin: Send + Sync {
    /// 稳定插件标识（如 `"apps"`, `"calculator"`）
    fn id(&self) -> &'static str;
    /// 中文展示名称
    fn name(&self) -> &'static str;
    /// 根据配置判断当前插件是否启用
    fn is_enabled(&self, config: &AppConfig) -> bool;
    /// 同步执行查询并返回候选结果列表
    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult>;
}
