use crate::config::AppConfig;
use crate::core::model::{BuiltInIcon, IconKey, ResultAction, SearchResult, SecondaryAction};
use crate::core::pinyin::PreparedQuery;
use crate::indexer::app_entry::{AppEntry, IndexedApp};
use crate::plugins::{Plugin, QueryContext};
use std::path::PathBuf;

/// 单次查询由本插件保留的最大候选数（路由器随后会再做全局截断）
const MAX_PLUGIN_RESULTS: usize = 200;

/// 一次查询中各索引（名称 / 别名 / 描述）中的最佳命中
struct BestMatch {
    /// 最佳命中得分
    score: i32,
    /// 标题命中字符索引；仅当最佳命中来自 `name_index` 时非空
    matched_indices: Vec<usize>,
}

/// 应用与绿色免安装软件搜索插件（支持全拼/首字母/多音字/别名/Frecency）
pub struct AppsPlugin;

impl AppsPlugin {
    pub fn new() -> Self {
        Self
    }

    /// 规范化路径键：统一分隔符并转 ASCII 小写（与索引去重逻辑保持一致）
    fn normalize_path_key(path: &str) -> String {
        path.trim().replace('/', "\\").to_ascii_lowercase()
    }

    /// 分别匹配名称、别名与描述索引，取最高分；仅名称命中时保留高亮索引
    fn best_match(app: &IndexedApp, query: &PreparedQuery) -> Option<BestMatch> {
        let mut best: Option<BestMatch> = None;

        if let Some(m) = app.name_index.match_prepared(query) {
            best = Some(BestMatch {
                score: m.score,
                matched_indices: m.matched_indices,
            });
        }

        // 别名命中：分数更高才替换（严格大于，同分时优先保留名称命中与高亮索引）
        for alias in &app.alias_indices {
            if let Some(m) = alias.match_prepared(query) {
                if best.as_ref().map_or(true, |b| m.score > b.score) {
                    best = Some(BestMatch {
                        score: m.score,
                        matched_indices: Vec::new(),
                    });
                }
            }
        }

        // 描述命中：同样只在分数更高时替换
        if let Some(desc) = &app.desc_index {
            if let Some(m) = desc.match_prepared(query) {
                if best.as_ref().map_or(true, |b| m.score > b.score) {
                    best = Some(BestMatch {
                        score: m.score,
                        matched_indices: Vec::new(),
                    });
                }
            }
        }

        best
    }

    /// 计算结果唯一标识：UWP 用 AUMID，本地程序用规范化小写路径
    fn result_id(entry: &AppEntry) -> String {
        match &entry.uwp_aumid {
            Some(aumid) => format!("uwp:{}", aumid),
            None => format!("app:{}", Self::normalize_path_key(&entry.target_path)),
        }
    }

    /// 副标题：绿色/便携软件固定展示来源标签 + 完整路径，其余优先展示描述
    fn build_subtitle(entry: &AppEntry) -> String {
        if let Some(aumid) = &entry.uwp_aumid {
            return format!("{} · {}", entry.source.label(), aumid);
        }
        if entry.source.is_portable() {
            return format!("{} · {}", entry.source.label(), entry.target_path);
        }
        if !entry.description.is_empty() {
            return format!("{} · {}", entry.description, entry.target_path);
        }
        entry.target_path.clone()
    }

    /// 构造单条应用结果
    fn build_result(entry: &AppEntry, best: BestMatch, id: String) -> SearchResult {
        let score = best.score;
        let is_uwp = entry.uwp_aumid.is_some();

        let icon = if is_uwp {
            IconKey::BuiltIn(BuiltInIcon::App)
        } else {
            IconKey::FilePath(
                entry
                    .lnk_path
                    .clone()
                    .unwrap_or_else(|| entry.target_path.clone()),
            )
        };

        let primary_action = match &entry.uwp_aumid {
            Some(aumid) => ResultAction::LaunchUwp {
                aumid: aumid.clone(),
            },
            // 统一直接启动目标 exe + 参数，避免 .lnk 带来的二次解析开销
            None => ResultAction::Launch {
                target: entry.target_path.clone(),
                args: entry.args.clone(),
                working_dir: entry.working_dir.clone(),
                as_admin: false,
            },
        };

        let secondary_actions = if is_uwp {
            Vec::new()
        } else {
            vec![
                SecondaryAction {
                    label: "以管理员身份运行".to_string(),
                    shortcut_hint: "Ctrl+Shift+Enter",
                    action: ResultAction::Launch {
                        target: entry.target_path.clone(),
                        args: entry.args.clone(),
                        working_dir: entry.working_dir.clone(),
                        as_admin: true,
                    },
                },
                SecondaryAction {
                    label: "打开所在文件夹".to_string(),
                    shortcut_hint: "Ctrl+O",
                    action: ResultAction::RevealInExplorer {
                        path: PathBuf::from(&entry.target_path),
                    },
                },
                SecondaryAction {
                    label: "复制路径".to_string(),
                    shortcut_hint: "Ctrl+C",
                    action: ResultAction::CopyText {
                        text: entry.target_path.clone(),
                    },
                },
            ]
        };

        SearchResult {
            id,
            plugin_id: "apps",
            title: entry.name.clone(),
            subtitle: Self::build_subtitle(entry),
            icon,
            score,
            matched_indices: best.matched_indices,
            require_confirm: false,
            primary_action,
            secondary_actions,
        }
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

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        let query = ctx.trimmed.trim();
        if query.is_empty() {
            return Vec::new();
        }

        let limit = ctx.config.general.max_results.min(MAX_PLUGIN_RESULTS);
        if limit == 0 {
            return Vec::new();
        }
        let query = PreparedQuery::new(query);
        let mut top: Vec<(&AppEntry, BestMatch, String)> = Vec::with_capacity(limit);
        for app in &ctx.catalog.items {
            let Some(mut best) = Self::best_match(app, &query) else {
                continue;
            };
            let entry = &app.entry;
            let id = Self::result_id(entry);
            best.score += entry.base_priority + ctx.frecency.boost_score(&id);
            // 分数降序、标题升序，完全相同的项按目录顺序保留。
            let pos = top.partition_point(|(other, hit, _)| {
                hit.score > best.score || (hit.score == best.score && other.name <= entry.name)
            });
            if pos < limit {
                if top.len() == limit {
                    top.pop();
                }
                top.insert(pos, (entry, best, id));
            }
        }
        top.into_iter()
            .map(|(entry, best, id)| Self::build_result(entry, best, id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frecency::FrecencyStore;
    use crate::indexer::app_entry::AppSource;
    use crate::indexer::AppCatalog;

    fn entry(name: &str, target: &str, source: AppSource, priority: i32) -> AppEntry {
        AppEntry {
            name: name.to_string(),
            target_path: target.to_string(),
            lnk_path: None,
            args: None,
            working_dir: None,
            uwp_aumid: None,
            description: String::new(),
            aliases: Vec::new(),
            source,
            base_priority: priority,
        }
    }

    fn run_query(
        entries: Vec<AppEntry>,
        query: &str,
        frecency: &FrecencyStore,
    ) -> Vec<SearchResult> {
        let config = AppConfig::default();
        let catalog = AppCatalog::from_entries(entries);
        let ctx = QueryContext {
            raw: query,
            trimmed: query,
            config: &config,
            catalog: &catalog,
            frecency,
        };
        AppsPlugin::new().query(&ctx)
    }

    #[test]
    fn top_k_retains_late_winner_and_stable_ties() {
        let mut entries: Vec<_> = (0..250)
            .map(|i| entry("微信", &format!("{i}.exe"), AppSource::StartMenu, 100))
            .collect();
        entries[249].base_priority += 1;
        let results = run_query(entries, "wx", &FrecencyStore::default());
        assert_eq!(results.len(), 8);
        assert_eq!(results[0].id, "app:249.exe");
        assert_eq!(results[7].id, "app:6.exe");
        assert!(results.iter().all(|r| r.matched_indices == [0, 1]));
    }

    #[test]
    fn matches_chinese_query_with_highlight() {
        let frecency = FrecencyStore::default();
        let entries = vec![entry(
            "微信",
            r"C:\Program Files\Tencent\WeChat\WeChat.exe",
            AppSource::StartMenu,
            100,
        )];
        let results = run_query(entries, "微信", &frecency);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "微信");
        assert_eq!(
            results[0].id,
            "app:c:\\program files\\tencent\\wechat\\wechat.exe"
        );
        // 名称命中时必须给出高亮索引，且与标题字符一一对应
        assert_eq!(results[0].matched_indices, vec![0, 1]);
        assert_eq!(results[0].plugin_id, "apps");
    }

    #[test]
    fn matches_full_pinyin_and_initials() {
        let frecency = FrecencyStore::default();
        let entries = vec![entry(
            "网易云音乐",
            r"D:\Apps\CloudMusic\cloudmusic.exe",
            AppSource::StartMenu,
            100,
        )];

        let full = run_query(entries.clone(), "wangyiyunyinyue", &frecency);
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].matched_indices.first(), Some(&0));
        assert_eq!(full[0].matched_indices.len(), 5);

        let initials = run_query(entries, "wyyyy", &frecency);
        assert_eq!(initials.len(), 1);
        assert_eq!(initials[0].matched_indices.first(), Some(&0));
        assert_eq!(initials[0].matched_indices.len(), 5);
        // 全拼命中通常比首字母命中得分更高
        assert!(full[0].score >= initials[0].score);
    }

    #[test]
    fn alias_hit_has_no_highlight_indices() {
        let frecency = FrecencyStore::default();
        let mut e = entry(
            "记事本",
            r"C:\Windows\System32\notepad.exe",
            AppSource::StartMenu,
            100,
        );
        e.aliases.push("Notepad Editor".to_string());
        let results = run_query(vec![e], "notepad editor", &frecency);
        assert_eq!(results.len(), 1);
        // 最佳命中来自别名索引，高亮索引必须为空（否则会与标题错位）
        assert!(results[0].matched_indices.is_empty());
    }

    #[test]
    fn portable_app_subtitle_and_actions() {
        let frecency = FrecencyStore::default();
        let entries = vec![entry(
            "便携工具",
            r"D:\Tools\Portable\Tool.exe",
            AppSource::PortableCustomDir,
            150,
        )];
        let results = run_query(entries, "便携工具", &frecency);
        assert_eq!(results.len(), 1);
        let r = &results[0];
        assert_eq!(r.subtitle, r"绿色软件 · D:\Tools\Portable\Tool.exe");
        assert_eq!(r.id, r"app:d:\tools\portable\tool.exe");
        assert_eq!(r.secondary_actions.len(), 3);
        assert_eq!(r.secondary_actions[0].shortcut_hint, "Ctrl+Shift+Enter");
        assert!(matches!(
            r.secondary_actions[0].action,
            ResultAction::Launch { as_admin: true, .. }
        ));
        assert!(matches!(
            r.secondary_actions[1].action,
            ResultAction::RevealInExplorer { .. }
        ));
        assert!(matches!(
            r.secondary_actions[2].action,
            ResultAction::CopyText { .. }
        ));
        assert!(matches!(
            r.primary_action,
            ResultAction::Launch {
                as_admin: false,
                ..
            }
        ));
        assert!(r.admin_action().is_some());
        assert!(r.reveal_action().is_some());
    }

    #[test]
    fn uwp_result_mapping() {
        let frecency = FrecencyStore::default();
        let mut e = entry("计算器", "", AppSource::Uwp, 100);
        e.uwp_aumid = Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".to_string());
        let results = run_query(vec![e], "计算器", &frecency);
        assert_eq!(results.len(), 1);
        let r = &results[0];
        assert_eq!(r.id, "uwp:Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::App));
        assert!(matches!(r.primary_action, ResultAction::LaunchUwp { .. }));
        assert!(r.secondary_actions.is_empty());
    }

    #[test]
    fn frecency_boost_reorders_equal_matches() {
        let mut frecency = FrecencyStore::default();
        let entries = vec![
            entry(
                "微信",
                r"D:\A\WeChat.exe",
                AppSource::PortableCustomDir,
                150,
            ),
            entry(
                "微信",
                r"D:\B\WeChat.exe",
                AppSource::PortableCustomDir,
                150,
            ),
        ];
        // 记录第二项的使用历史，使其获得 Frecency 加权
        frecency.record_use(r"app:d:\b\wechat.exe");

        let results = run_query(entries, "微信", &frecency);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id, r"app:d:\b\wechat.exe");
        assert!(results[0].score > results[1].score);
    }

    #[test]
    fn empty_query_returns_nothing() {
        let frecency = FrecencyStore::default();
        let entries = vec![entry("微信", r"D:\A\WeChat.exe", AppSource::StartMenu, 100)];
        assert!(run_query(entries, "   ", &frecency).is_empty());
    }
}
