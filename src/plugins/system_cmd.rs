use crate::config::AppConfig;
use crate::core::model::{
    BuiltInIcon, IconKey, ResultAction, SearchResult, SystemCommandKind,
};
use crate::core::pinyin::{PinyinIndex, PreparedQuery};
use crate::plugins::{Plugin, QueryContext};
use std::sync::OnceLock;

/// 单条系统命令静态定义与预编译拼音索引
struct SystemCmdEntry {
    kind: SystemCommandKind,
    /// 稳定唯一标识（用于 Frecency）
    id: &'static str,
    /// 中文标题
    title: &'static str,
    /// 副标题说明
    subtitle: &'static str,
    /// 是否需要二次回车确认
    require_confirm: bool,
    /// 标题拼音索引
    title_index: PinyinIndex,
    /// 别名的拼音/子串索引
    alias_indices: Vec<PinyinIndex>,
}

impl SystemCmdEntry {
    fn new(
        kind: SystemCommandKind,
        id: &'static str,
        title: &'static str,
        subtitle: &'static str,
        aliases: &'static [&'static str],
        require_confirm: bool,
    ) -> Self {
        let title_index = PinyinIndex::new(title);
        let alias_indices = aliases.iter().map(|a| PinyinIndex::new(a)).collect();
        Self {
            kind,
            id,
            title,
            subtitle,
            require_confirm,
            title_index,
            alias_indices,
        }
    }

    /// 对标题与全部别名执行匹配，返回 `(得分, 标题内命中字符下标)`
    fn match_query(&self, query: &PreparedQuery) -> Option<(i32, Vec<usize>)> {
        let mut best: Option<(i32, Vec<usize>)> = self
            .title_index
            .match_prepared(query)
            .map(|m| (m.score, m.matched_indices));

        for alias_idx in &self.alias_indices {
            if let Some(m) = alias_idx.match_prepared(query) {
                // 别名命中略低于标题直接命中，但命中片段更长时仍可胜出
                let score = m.score - 15;
                if best.as_ref().map_or(true, |(best_score, _)| score > *best_score) {
                    best = Some((score, Vec::new()));
                }
            }
        }
        best
    }
}

/// 全局只初始化一次的系统命令表（约 8 项，全部预编译拼音索引）
fn cmd_table() -> &'static [SystemCmdEntry] {
    static TABLE: OnceLock<Vec<SystemCmdEntry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        vec![
            SystemCmdEntry::new(
                SystemCommandKind::Lock,
                "syscmd:lock",
                "锁屏",
                "锁定当前桌面会话 (Win+L)",
                &["lock", "lock screen", "lock computer", "suoping"],
                false,
            ),
            SystemCmdEntry::new(
                SystemCommandKind::Sleep,
                "syscmd:sleep",
                "睡眠",
                "让计算机进入低功耗睡眠状态",
                &["sleep", "suspend", "shuimian"],
                false,
            ),
            SystemCmdEntry::new(
                SystemCommandKind::Hibernate,
                "syscmd:hibernate",
                "休眠",
                "将内存状态保存到磁盘后关闭电源",
                &["hibernate", "hibernation", "xiumian"],
                false,
            ),
            SystemCmdEntry::new(
                SystemCommandKind::Shutdown,
                "syscmd:shutdown",
                "关机",
                "关闭计算机（需二次确认）",
                &["shutdown", "shut down", "power off", "guanji", "gj"],
                true,
            ),
            SystemCmdEntry::new(
                SystemCommandKind::Restart,
                "syscmd:restart",
                "重启",
                "重新启动计算机（需二次确认）",
                &["restart", "reboot", "chongqi", "cq", "zq"],
                true,
            ),
            SystemCmdEntry::new(
                SystemCommandKind::SignOut,
                "syscmd:signout",
                "注销",
                "注销当前用户并返回登录界面（需二次确认）",
                &["sign out", "signout", "log out", "logout", "zhuxiao"],
                true,
            ),
            SystemCmdEntry::new(
                SystemCommandKind::EmptyRecycleBin,
                "syscmd:empty-recycle-bin",
                "清空回收站",
                "永久删除回收站中的所有文件（需二次确认）",
                &[
                    "empty recycle bin",
                    "recycle bin",
                    "empty recycle",
                    "qingkong huishouzhan",
                ],
                true,
            ),
            SystemCmdEntry::new(
                SystemCommandKind::RestartExplorer,
                "syscmd:restart-explorer",
                "重启资源管理器",
                "重启 Windows 资源管理器 explorer.exe",
                &[
                    "restart explorer",
                    "explorer",
                    "chongqi ziyuanguanliqi",
                    "ziyuanguanliqi",
                ],
                false,
            ),
        ]
    })
}

/// Windows 系统电源与维护命令插件（锁屏/睡眠/休眠/关机/重启/注销/清空回收站/重启资源管理器）
pub struct SystemCmdPlugin;

impl SystemCmdPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for SystemCmdPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SystemCmdPlugin {
    fn id(&self) -> &'static str {
        "system_cmd"
    }

    fn name(&self) -> &'static str {
        "系统命令"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.system_cmd_enabled
    }

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        let query = ctx.trimmed.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let prepared = PreparedQuery::new(query);

        let mut results = Vec::new();
        for entry in cmd_table() {
            let Some((match_score, matched_indices)) = entry.match_query(&prepared) else {
                continue;
            };
            results.push(SearchResult {
                id: entry.id.to_string(),
                plugin_id: "system_cmd",
                title: entry.title.to_string(),
                subtitle: entry.subtitle.to_string(),
                icon: IconKey::BuiltIn(BuiltInIcon::SystemCmd),
                score: 900 + match_score,
                matched_indices,
                require_confirm: entry.require_confirm,
                primary_action: ResultAction::SystemCommand { kind: entry.kind },
                secondary_actions: Vec::new(),
            });
        }

        results.sort_by(|a, b| b.score.cmp(&a.score));
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frecency::FrecencyStore;
    use crate::indexer::AppCatalog;

    fn query_cmd(input: &str) -> Vec<SearchResult> {
        let cfg = AppConfig::default();
        let catalog = AppCatalog::default();
        let frecency = FrecencyStore::default();
        let ctx = QueryContext {
            raw: input,
            trimmed: input.trim(),
            config: &cfg,
            catalog: &catalog,
            frecency: &frecency,
        };
        SystemCmdPlugin::new().query(&ctx)
    }

    fn kind_of(r: &SearchResult) -> SystemCommandKind {
        match r.primary_action {
            ResultAction::SystemCommand { kind } => kind,
            ref other => panic!("主动作应为 SystemCommand，实际为 {:?}", other),
        }
    }

    #[test]
    fn chinese_title_matches() {
        let r = query_cmd("锁屏");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Lock);
        let r = query_cmd("关机");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Shutdown);
        let r = query_cmd("回收站");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::EmptyRecycleBin);
    }

    #[test]
    fn pinyin_and_initials_match() {
        let r = query_cmd("suoping");
        assert!(!r.is_empty());
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Lock);

        let r = query_cmd("gj");
        assert!(!r.is_empty());
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Shutdown);

        let r = query_cmd("cq");
        assert!(!r.is_empty());
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Restart);

        let r = query_cmd("guanji");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Shutdown);
        let r = query_cmd("chongqi");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Restart);
        let r = query_cmd("shuimian");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Sleep);
        let r = query_cmd("xiumian");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Hibernate);
        let r = query_cmd("zhuxiao");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::SignOut);
    }

    #[test]
    fn english_aliases_match() {
        let r = query_cmd("lock");
        assert!(!r.is_empty());
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Lock);

        let r = query_cmd("shutdown");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Shutdown);

        let r = query_cmd("reboot");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Restart);

        let r = query_cmd("sleep");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::Sleep);

        let r = query_cmd("restart explorer");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::RestartExplorer);

        let r = query_cmd("recycle bin");
        assert_eq!(kind_of(&r[0]), SystemCommandKind::EmptyRecycleBin);
    }

    #[test]
    fn confirm_flags_are_correct() {
        let confirm_kinds = [
            ("shutdown", SystemCommandKind::Shutdown, true),
            ("restart", SystemCommandKind::Restart, true),
            ("sign out", SystemCommandKind::SignOut, true),
            ("empty recycle bin", SystemCommandKind::EmptyRecycleBin, true),
            ("lock", SystemCommandKind::Lock, false),
            ("sleep", SystemCommandKind::Sleep, false),
            ("hibernate", SystemCommandKind::Hibernate, false),
            ("restart explorer", SystemCommandKind::RestartExplorer, false),
        ];
        for (query, expected_kind, confirm) in confirm_kinds {
            let results = query_cmd(query);
            let hit = results
                .iter()
                .find(|r| kind_of(r) == expected_kind)
                .unwrap_or_else(|| panic!("查询 {} 应命中 {:?}", query, expected_kind));
            assert_eq!(hit.require_confirm, confirm, "{} 的二次确认标记不正确", query);
            assert_eq!(hit.icon, IconKey::BuiltIn(BuiltInIcon::SystemCmd));
            assert_eq!(hit.plugin_id, "system_cmd");
        }
    }

    #[test]
    fn result_fields_and_empty_query() {
        assert!(query_cmd("").is_empty());
        assert!(query_cmd("zzzzzzzz").is_empty());

        let results = query_cmd("suoping");
        let r = &results[0];
        assert_eq!(r.title, "锁屏");
        assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::SystemCmd));
        assert!(r.score > 900);
        assert!(!r.subtitle.is_empty());
        assert_eq!(cmd_table().len(), 8);
    }
}
