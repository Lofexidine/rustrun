use crate::config::AppConfig;
use crate::core::frecency::FrecencyStore;
use crate::core::model::SearchResult;
use crate::indexer::AppCatalog;
use crate::plugins::{
    apps::AppsPlugin, calculator::CalculatorPlugin, everything::EverythingPlugin,
    shell::ShellPlugin, system_cmd::SystemCmdPlugin, unit_converter::UnitConverterPlugin,
    web_search::WebSearchPlugin, win_settings::WinSettingsPlugin,
    window_walker::WindowWalkerPlugin, Plugin, QueryContext,
};

/// Everything 异步查询触发模式判定结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EverythingQueryMode {
    Disabled,
    Exclusive { query: String, max_results: usize },
    GlobalMixed { query: String, max_results: usize },
}

/// 统一查询路由器：同步瞬时调度本地插件 + 异步防抖合并 Everything 结果
pub struct QueryRouter {
    plugins: Vec<Box<dyn Plugin>>,
    everything_plugin: EverythingPlugin,
}

impl Default for QueryRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl QueryRouter {
    pub fn new() -> Self {
        Self {
            plugins: vec![
                Box::new(AppsPlugin::new()),
                Box::new(CalculatorPlugin::new()),
                Box::new(UnitConverterPlugin::new()),
                Box::new(SystemCmdPlugin::new()),
                Box::new(WindowWalkerPlugin::new()),
                Box::new(ShellPlugin::new()),
                Box::new(WinSettingsPlugin::new()),
                Box::new(WebSearchPlugin::new()),
            ],
            everything_plugin: EverythingPlugin::new(),
        }
    }

    pub fn everything_plugin(&self) -> &EverythingPlugin {
        &self.everything_plugin
    }

    /// 判断当前输入应如何触发 Everything（关闭 / 前缀独占 / 全局异步混排）
    pub fn classify_everything(&self, raw_query: &str, config: &AppConfig) -> EverythingQueryMode {
        if !config.everything.enabled {
            return EverythingQueryMode::Disabled;
        }
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return EverythingQueryMode::Disabled;
        }
        for prefix in &config.everything.prefixes {
            let p = prefix.trim();
            if p.is_empty() {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix(p) {
                if rest.starts_with(' ') {
                    return EverythingQueryMode::Exclusive {
                        query: rest.trim().to_string(),
                        max_results: config.everything.prefix_max_results,
                    };
                }
            }
        }
        if config.everything.global_mixed && trimmed.chars().count() >= 2 {
            return EverythingQueryMode::GlobalMixed {
                query: trimmed.to_string(),
                max_results: config.everything.global_max_results,
            };
        }
        EverythingQueryMode::Disabled
    }

    /// 同步瞬时执行全部本地内存插件（目标 < 2ms）
    pub fn query_sync(
        &self,
        raw_query: &str,
        config: &AppConfig,
        catalog: &AppCatalog,
        frecency: &FrecencyStore,
    ) -> Vec<SearchResult> {
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if matches!(
            self.classify_everything(raw_query, config),
            EverythingQueryMode::Exclusive { .. }
        ) {
            return Vec::new();
        }
        let ctx = QueryContext {
            raw: raw_query,
            trimmed,
            config,
            catalog,
            frecency,
        };
        let mut results = Vec::new();
        for plugin in &self.plugins {
            if plugin.is_enabled(config) {
                results.extend(plugin.query(&ctx));
            }
        }
        results.sort_by(|a, b| b.score.cmp(&a.score));
        results.truncate(config.general.max_results);
        results
    }

    /// 将异步返回的 Everything 结果与本地同步结果合并排序
    pub fn merge_async_results(
        &self,
        mut sync_results: Vec<SearchResult>,
        ev_results: Vec<SearchResult>,
        max_results: usize,
        exclusive_ev: bool,
    ) -> Vec<SearchResult> {
        if exclusive_ev {
            return ev_results.into_iter().take(max_results).collect();
        }
        sync_results.extend(ev_results);
        sync_results.sort_by(|a, b| b.score.cmp(&a.score));
        sync_results.truncate(max_results);
        sync_results
    }
}
