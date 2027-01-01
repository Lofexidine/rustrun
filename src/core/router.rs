use crate::config::AppConfig;
use crate::core::frecency::FrecencyStore;
use crate::core::model::{IconKey, ResultAction, SearchResult};
use crate::core::prefix::exclusive_prefix;
use crate::indexer::AppCatalog;
use crate::plugins::{
    apps::AppsPlugin, calculator::CalculatorPlugin, everything::EverythingPlugin,
    shell::ShellPlugin, system_cmd::SystemCmdPlugin, unit_converter::UnitConverterPlugin,
    web_search::WebSearchPlugin, win_settings::WinSettingsPlugin,
    window_walker::WindowWalkerPlugin, Plugin, QueryContext,
};
use std::collections::HashSet;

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

/// 规范化路径键：统一分隔符并转 ASCII 小写
fn normalize_path_key(path: &str) -> String {
    path.trim().replace('/', "\\").to_ascii_lowercase()
}

/// 计算一条结果参与去重的全部键（`id` + 规范化路径）
fn dedup_keys(result: &SearchResult) -> Vec<String> {
    let mut keys = Vec::with_capacity(3);
    let id = result.id.trim().to_ascii_lowercase();
    if !id.is_empty() {
        keys.push(format!("id:{}", id));
    }

    // 主动作中的目标路径（例如本地应用与 Everything 文件可能是同一路径）
    if let ResultAction::Launch { target, .. } = &result.primary_action {
        let normalized = normalize_path_key(target);
        if !normalized.is_empty() {
            keys.push(format!("path:{}", normalized));
        }
    }

    // 图标路径同样参与去重（.lnk 与目标 exe 可能指向同一文件）
    if let IconKey::FilePath(path) = &result.icon {
        let normalized = normalize_path_key(path);
        if !normalized.is_empty() {
            keys.push(format!("path:{}", normalized));
        }
    }

    keys
}

/// 按 `id` 或规范化路径去重，保留分数最高的条目
fn dedup_results(results: Vec<SearchResult>) -> Vec<SearchResult> {
    // 先按分数降序排列，保证先出现的是高分项
    let mut sorted = results;
    sorted.sort_by(|a, b| b.score.cmp(&a.score));

    let mut seen: HashSet<String> = HashSet::with_capacity(sorted.len());
    let mut out: Vec<SearchResult> = Vec::with_capacity(sorted.len());

    for result in sorted {
        let keys = dedup_keys(&result);
        if keys.iter().any(|k| seen.contains(k)) {
            continue;
        }
        for k in keys {
            seen.insert(k);
        }
        out.push(result);
    }

    out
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
        // 本地独占查询优先，避免将命令或窗口查询交给 Everything。
        if !config.everything.enabled || self.exclusive_plugin(raw_query, config).is_some() {
            return EverythingQueryMode::Disabled;
        }
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return EverythingQueryMode::Disabled;
        }

        // 独占前缀（大小写不敏感，如 `f ` / `F ` / `ev ` / `EV `）
        for prefix in &config.everything.prefixes {
            if let Some(rest) = exclusive_prefix(raw_query, prefix) {
                return EverythingQueryMode::Exclusive {
                    query: rest.to_owned(),
                    max_results: config.everything.prefix_max_results,
                };
            }
        }

        // 全局混排：至少两个字符才触发，避免单字符查询造成无谓 IPC
        if config.everything.global_mixed && trimmed.chars().count() >= 2 {
            return EverythingQueryMode::GlobalMixed {
                query: trimmed.to_string(),
                max_results: config.everything.global_max_results,
            };
        }

        EverythingQueryMode::Disabled
    }

    /// 判断当前输入是否命中本地独占前缀插件（Shell / Window Walker）
    ///
    /// 返回 `(插件标识, 去除前缀后的查询文本)`。
    pub fn exclusive_plugin<'a>(
        &self,
        raw_query: &'a str,
        config: &AppConfig,
    ) -> Option<(&'static str, &'a str)> {
        if config.plugins.shell_enabled {
            if let Some(rest) = exclusive_prefix(raw_query, &config.plugins.shell_prefix) {
                return Some(("shell", rest));
            }
        }
        if config.plugins.window_walker_enabled {
            if let Some(rest) = exclusive_prefix(raw_query, &config.plugins.window_walker_prefix) {
                return Some(("window_walker", rest));
            }
        }
        None
    }

    /// 同步瞬时执行全部本地内存插件（目标 < 2ms）
    pub fn query_sync(
        &self,
        raw_query: &str,
        config: &AppConfig,
        catalog: &AppCatalog,
        frecency: &FrecencyStore,
    ) -> Vec<SearchResult> {
        let mode = self.classify_everything(raw_query, config);
        if matches!(mode, EverythingQueryMode::Exclusive { .. }) {
            return Vec::new();
        }
        self.query_local(raw_query, config, catalog, frecency)
    }

    /// 调用者已排除 Everything 独占模式。
    pub(crate) fn query_local(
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
        // 只运行命中的本地独占插件，保留原始输入中的前缀与分隔空白。
        let exclusive = self.exclusive_plugin(raw_query, config);

        let ctx = QueryContext {
            raw: raw_query,
            trimmed,
            config,
            catalog,
            frecency,
        };

        let mut results = Vec::new();
        for plugin in &self.plugins {
            if !plugin.is_enabled(config) {
                continue;
            }
            if let Some((only_id, _)) = &exclusive {
                if plugin.id() != *only_id {
                    continue;
                }
            }
            results.extend(plugin.query(&ctx));
        }

        results.sort_by(|a, b| b.score.cmp(&a.score));
        results.truncate(config.general.max_results);
        results
    }

    /// 将异步返回的 Everything 结果与本地同步结果合并排序
    ///
    /// 按 `id` 或规范化路径去重并保留高分项，确保已在本地域命中的绿色软件
    /// 不会被 Everything 重复展示。
    pub fn merge_async_results(
        &self,
        sync_results: Vec<SearchResult>,
        ev_results: Vec<SearchResult>,
        max_results: usize,
        exclusive_ev: bool,
    ) -> Vec<SearchResult> {
        if exclusive_ev {
            let mut out = dedup_results(ev_results);
            out.truncate(max_results);
            return out;
        }

        let mut merged = sync_results;
        merged.extend(ev_results);
        let mut out = dedup_results(merged);
        out.truncate(max_results);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::BuiltInIcon;
    use crate::indexer::app_entry::{AppEntry, AppSource};

    fn entry(name: &str, target: &str) -> AppEntry {
        AppEntry {
            name: name.to_string(),
            target_path: target.to_string(),
            lnk_path: None,
            args: None,
            working_dir: None,
            uwp_aumid: None,
            description: String::new(),
            aliases: Vec::new(),
            source: AppSource::PortableCustomDir,
            base_priority: 150,
        }
    }

    fn make_result(id: &str, title: &str, score: i32, path: Option<&str>) -> SearchResult {
        let target = path.unwrap_or("").to_string();
        SearchResult {
            id: id.to_string(),
            plugin_id: "test",
            title: title.to_string(),
            subtitle: String::new(),
            icon: match path {
                Some(p) => IconKey::FilePath(p.to_string()),
                None => IconKey::BuiltIn(BuiltInIcon::File),
            },
            score,
            matched_indices: Vec::new(),
            require_confirm: false,
            primary_action: ResultAction::Launch {
                target,
                args: None,
                working_dir: None,
                as_admin: false,
            },
            secondary_actions: Vec::new(),
        }
    }

    #[test]
    fn prefix_matching_is_case_insensitive() {
        let cfg = AppConfig::default();
        let router = QueryRouter::new();

        for raw in ["f doc", "F doc", "f  doc", " F doc"] {
            match router.classify_everything(raw, &cfg) {
                EverythingQueryMode::Exclusive { query, max_results } => {
                    assert_eq!(query, "doc");
                    assert_eq!(max_results, cfg.everything.prefix_max_results);
                }
                other => panic!("`{}` 应判定为独占模式，实际 {:?}", raw, other),
            }
        }

        for raw in ["ev report", "EV report", "Ev report"] {
            assert!(matches!(
                router.classify_everything(raw, &cfg),
                EverythingQueryMode::Exclusive { .. }
            ));
        }

        // 前缀后必须紧跟空白：普通单词不应被当作独占前缀
        assert!(matches!(
            router.classify_everything("foo", &cfg),
            EverythingQueryMode::GlobalMixed { .. }
        ));
        // 单字符既不是独占前缀（缺少分隔空白），也不满足混排的最小长度
        assert_eq!(
            router.classify_everything("f", &cfg),
            EverythingQueryMode::Disabled
        );
    }

    #[test]
    fn classify_everything_modes() {
        let mut cfg = AppConfig::default();
        let router = QueryRouter::new();

        // 单字符不触发全局混排
        assert_eq!(
            router.classify_everything("a", &cfg),
            EverythingQueryMode::Disabled
        );
        // 空白输入不触发
        assert_eq!(
            router.classify_everything("   ", &cfg),
            EverythingQueryMode::Disabled
        );
        // 仅前缀 + 空白：独占但查询为空
        assert_eq!(
            router.classify_everything("f ", &cfg),
            EverythingQueryMode::Exclusive {
                query: String::new(),
                max_results: cfg.everything.prefix_max_results
            }
        );

        // 关闭 Everything 后一律不触发
        cfg.everything.enabled = false;
        assert_eq!(
            router.classify_everything("f doc", &cfg),
            EverythingQueryMode::Disabled
        );
        assert_eq!(
            router.classify_everything("doc", &cfg),
            EverythingQueryMode::Disabled
        );
    }

    #[test]
    fn exclusive_prefixes_are_recognized() {
        let cfg = AppConfig::default();
        let router = QueryRouter::new();

        assert_eq!(
            router.exclusive_plugin(">Get-Process", &cfg),
            Some(("shell", "Get-Process"))
        );
        assert_eq!(
            router.exclusive_plugin("W chrome", &cfg),
            Some(("window_walker", "chrome"))
        );
        // 普通搜索不应被识别为独占
        assert_eq!(router.exclusive_plugin("word", &cfg), None);
        assert_eq!(router.exclusive_plugin("chrome", &cfg), None);

        // 插件被禁用后不再识别
        let mut disabled = AppConfig::default();
        disabled.plugins.shell_enabled = false;
        disabled.plugins.window_walker_enabled = false;
        assert_eq!(router.exclusive_plugin(">cmd", &disabled), None);
        assert_eq!(router.exclusive_plugin("w chrome", &disabled), None);
    }

    #[test]
    fn query_sync_returns_nothing_for_everything_exclusive() {
        let cfg = AppConfig::default();
        let router = QueryRouter::new();
        let catalog = AppCatalog::from_entries(vec![entry("微信", r"D:\Apps\WeChat.exe")]);
        let frecency = FrecencyStore::default();

        assert!(router
            .query_sync("f doc", &cfg, &catalog, &frecency)
            .is_empty());
        // 非独占输入可以命中本地应用索引
        assert!(!router
            .query_sync("微信", &cfg, &catalog, &frecency)
            .is_empty());
    }

    #[test]
    fn query_sync_only_runs_exclusive_plugin() {
        let cfg = AppConfig::default();
        let router = QueryRouter::new();
        let catalog = AppCatalog::from_entries(vec![entry("微信", r"D:\Apps\WeChat.exe")]);
        let frecency = FrecencyStore::default();

        let shell = router.query_sync(">微信", &cfg, &catalog, &frecency);
        assert_eq!(shell.len(), 1);
        assert_eq!(shell[0].id, "shell:run");
        assert!(matches!(&shell[0].primary_action,
            ResultAction::RunShell { command, as_admin: false } if command == "微信"));

        let mut router = router;
        router.plugins.retain(|p| p.id() != "window_walker");
        router
            .plugins
            .push(Box::new(WindowWalkerPlugin::with_test_window("微信")));
        let walker = router.query_sync("w 微信", &cfg, &catalog, &frecency);
        assert_eq!(walker.len(), 1);
        assert_eq!(walker[0].plugin_id, "window_walker");
        assert_eq!(
            walker[0].primary_action,
            ResultAction::ActivateWindow { hwnd: 42 }
        );
        let all_windows = router.query_sync("w ", &cfg, &catalog, &frecency);
        assert_eq!(all_windows.len(), 1);
        assert_eq!(all_windows[0].primary_action, walker[0].primary_action);
    }

    #[test]
    fn local_exclusive_queries_never_reach_everything() {
        let router = QueryRouter::new();
        let mut cfg = AppConfig::default();
        for raw in [">echo hi", "  > echo hi", "w chrome", "W  微信"] {
            assert_eq!(
                router.classify_everything(raw, &cfg),
                EverythingQueryMode::Disabled
            );
        }
        cfg.everything.prefixes.push(">".into());
        assert_eq!(
            router.classify_everything(">echo", &cfg),
            EverythingQueryMode::Disabled
        );
        cfg.plugins.shell_enabled = false;
        cfg.plugins.window_walker_enabled = false;
        assert!(matches!(
            router.classify_everything(">echo", &cfg),
            EverythingQueryMode::Exclusive { .. }
        ));
        assert!(matches!(
            router.classify_everything("w chrome", &cfg),
            EverythingQueryMode::GlobalMixed { .. }
        ));
    }

    #[test]
    fn word_shell_prefix_respects_case_and_boundaries() {
        let router = QueryRouter::new();
        let mut cfg = AppConfig::default();
        cfg.plugins.shell_prefix = "run".into();
        let catalog = AppCatalog::default();
        let history = FrecencyStore::default();
        let query = |raw: &str| router.query_sync(raw, &cfg, &catalog, &history);
        for raw in ["runner", "run", "run.exe"] {
            assert!(query(raw).iter().all(|r| r.plugin_id != "shell"));
        }
        assert_eq!(query("run ")[0].primary_action, ResultAction::Noop);
        let results = query("  RUN\techo  hi");
        assert_eq!(results.len(), 1);
        assert!(matches!(&results[0].primary_action,
            ResultAction::RunShell { command, .. } if command == "echo  hi"));
    }

    #[test]
    fn merge_dedups_by_normalized_path_keeping_high_score() {
        let router = QueryRouter::new();

        // 本地应用已命中的绿色软件
        let app = make_result(
            r"app:d:\tools\tool.exe",
            "便携工具",
            800,
            Some(r"D:\Tools\tool.exe"),
        );
        // Everything 返回的同路径文件（路径大小写/分隔符不同）
        let ev_same = make_result(
            r"file:d:\tools\tool.exe",
            "tool.exe",
            350,
            Some(r"D:/Tools/Tool.exe"),
        );
        let ev_other = make_result(
            r"file:d:\docs\readme.txt",
            "readme.txt",
            340,
            Some(r"D:\Docs\readme.txt"),
        );

        let merged = router.merge_async_results(vec![app], vec![ev_same, ev_other], 10, false);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].title, "便携工具");
        assert_eq!(merged[1].title, "readme.txt");
    }

    #[test]
    fn merge_dedups_by_id_and_keeps_high_score() {
        let router = QueryRouter::new();
        let low = make_result("dup", "低分", 100, None);
        let high = make_result("DUP", "高分", 500, None);

        let merged = router.merge_async_results(vec![low], vec![high], 10, false);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].title, "高分");
    }

    #[test]
    fn merge_exclusive_uses_only_everything_results() {
        let router = QueryRouter::new();
        let sync = make_result("app:x", "应用", 900, Some(r"D:\x.exe"));
        let ev = make_result("file:y", "文件", 900, Some(r"D:\y.exe"));

        let merged = router.merge_async_results(vec![sync], vec![ev], 10, true);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].title, "文件");
    }

    #[test]
    #[ignore = "Release 下单独运行，避免其他测试干扰计时"]
    fn search_baseline() {
        use std::{
            hash::{DefaultHasher, Hash, Hasher},
            time::Instant,
        };
        let router = QueryRouter::new();
        let mut cfg = AppConfig::default();
        let history = FrecencyStore::default();
        let names = [
            "微信",
            "网易云音乐",
            "Visual Studio Code",
            "Windows Terminal",
            "重庆银行",
            "文件管理器",
            "PowerShell",
            "Calculator",
        ];
        let catalog = AppCatalog::from_entries(
            (0..1000)
                .map(|i| {
                    let mut e = entry(
                        &format!("{} {i}", names[i % names.len()]),
                        &format!(r"D:\Apps\{i}.exe"),
                    );
                    e.aliases.push(format!("AppTool{i}"));
                    e.description = format!("Desktop utility {i}");
                    e
                })
                .collect(),
        );
        let mut hash = DefaultHasher::new();
        for windows in [false, true] {
            cfg.plugins.window_walker_enabled = windows;
            cfg.plugins.apps_enabled = !windows;
            for q in [
                "a", "wx", "weixin", "微信", "cqyh", "vsc", "zzzzzzzz", "w", "w ",
            ] {
                let run = || router.query_sync(q, &cfg, &catalog, &history);
                let results = run();
                if !windows {
                    format!("{results:?}").hash(&mut hash);
                }
                let mut samples = [0; 101];
                for t in &mut samples {
                    let start = Instant::now();
                    drop(std::hint::black_box(run()));
                    *t = start.elapsed().as_micros();
                }
                samples.sort_unstable();
                println!(
                    "windows={windows} {q:?} n={} p50={} p95={} us",
                    results.len(),
                    samples[50],
                    samples[95]
                );
            }
        }
        println!("local results hash {:x}", hash.finish());
    }

    #[test]
    fn merge_respects_max_results() {
        let router = QueryRouter::new();
        let sync = vec![
            make_result("a", "A", 900, None),
            make_result("b", "B", 800, None),
        ];
        let ev = vec![make_result("c", "C", 350, None)];
        let merged = router.merge_async_results(sync, ev, 2, false);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].title, "A");
        assert_eq!(merged[1].title, "B");
    }
}
