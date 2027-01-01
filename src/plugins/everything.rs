use crate::core::model::{BuiltInIcon, IconKey, ResultAction, SearchResult, SecondaryAction};
use crate::everything::ipc::{EverythingClient, EverythingError, EverythingItem};
use std::path::PathBuf;

/// 独占前缀模式的首条结果基础分（高于任何本地应用结果）
const EXCLUSIVE_BASE_SCORE: i32 = 900;
/// 全局混排模式的基础分（刻意排在应用结果之后，避免文件淹没应用）
const GLOBAL_BASE_SCORE: i32 = 350;
/// 每条结果的递减步长
const SCORE_STEP: i32 = 10;
/// 分数下限，防止排名靠后时出现负分
const MIN_SCORE: i32 = 10;

/// 规范化路径键：统一分隔符并转 ASCII 小写，用于结果去重
fn normalize_path_key(path: &str) -> String {
    path.trim().replace('/', "\\").to_ascii_lowercase()
}

/// 将字节数格式化为易读的文件大小（如 `1.2 MB`）
pub fn format_file_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

    if bytes < 1024 {
        return format!("{} B", bytes);
    }

    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }

    // 大数值省略小数位，避免副标题过长
    if value >= 100.0 {
        format!("{:.0} {}", value, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

/// Everything 文件搜索结果转换与异步查询适配插件
pub struct EverythingPlugin;

impl EverythingPlugin {
    pub fn new() -> Self {
        Self
    }

    /// 执行 Everything IPC 查询并转换为统一的 `SearchResult` 列表
    pub fn search_async(
        &self,
        client: &EverythingClient,
        query: &str,
        max_results: usize,
        exclusive: bool,
    ) -> Vec<SearchResult> {
        if max_results == 0 {
            return Vec::new();
        }
        let raw = client.query(query.trim(), max_results);
        Self::results_from_query(raw, max_results, exclusive)
    }

    /// 将 IPC 查询结果映射为搜索结果；`Err` 时按独占/混排模式决定降级策略
    pub fn results_from_query(
        raw: Result<Vec<EverythingItem>, EverythingError>,
        max_results: usize,
        exclusive: bool,
    ) -> Vec<SearchResult> {
        match raw {
            Ok(items) => items
                .into_iter()
                .take(max_results)
                .enumerate()
                .map(|(rank, item)| Self::item_to_result(item, rank, exclusive))
                .collect(),
            // Everything 未运行：独占模式下给出明确提示，混排模式静默降级
            Err(EverythingError::NotRunning) => {
                if exclusive {
                    vec![Self::not_running_notice()]
                } else {
                    Vec::new()
                }
            }
            // 其他错误（超时/协议/系统错误）：独占模式给出可读提示，混排模式静默降级
            Err(err) => {
                if exclusive {
                    vec![Self::error_notice(&err)]
                } else {
                    Vec::new()
                }
            }
        }
    }

    /// 将单条 EverythingItem 映射为 SearchResult
    pub fn item_to_result(item: EverythingItem, rank: usize, exclusive: bool) -> SearchResult {
        let base = if exclusive {
            EXCLUSIVE_BASE_SCORE
        } else {
            GLOBAL_BASE_SCORE
        };
        let score = base
            .saturating_sub((rank as i32).saturating_mul(SCORE_STEP))
            .max(MIN_SCORE);

        let id = format!("file:{}", normalize_path_key(&item.full_path));

        // 副标题：目录 · 大小（文件夹无大小时标注“文件夹”）
        let dir = if item.path.trim().is_empty() {
            item.full_path.clone()
        } else {
            item.path.clone()
        };
        let subtitle = match (item.is_folder, item.size) {
            (_, Some(size)) => format!("{} · {}", dir, format_file_size(size)),
            (true, None) => format!("{} · 文件夹", dir),
            (false, None) => dir,
        };

        let working_dir = if item.path.trim().is_empty() {
            None
        } else {
            Some(item.path.clone())
        };

        SearchResult {
            id,
            plugin_id: "everything",
            title: item.name.clone(),
            subtitle,
            icon: IconKey::FilePath(item.full_path.clone()),
            score,
            matched_indices: Vec::new(),
            require_confirm: false,
            primary_action: ResultAction::Launch {
                target: item.full_path.clone(),
                args: None,
                working_dir,
                as_admin: false,
            },
            secondary_actions: vec![
                SecondaryAction {
                    label: "打开所在文件夹".to_string(),
                    shortcut_hint: "Ctrl+O",
                    action: ResultAction::RevealInExplorer {
                        path: PathBuf::from(&item.full_path),
                    },
                },
                SecondaryAction {
                    label: "复制路径".to_string(),
                    shortcut_hint: "Ctrl+C",
                    action: ResultAction::CopyText {
                        text: item.full_path.clone(),
                    },
                },
            ],
        }
    }

    /// Everything 未运行时的友好提示项
    fn not_running_notice() -> SearchResult {
        Self::notice(
            "everything:not_running",
            "Everything 未运行",
            "请先启动 Everything，并在「工具 → 选项 → 常规」中开启 IPC 后重试",
        )
    }

    /// 其他 IPC 错误时的提示项
    fn error_notice(err: &EverythingError) -> SearchResult {
        Self::notice(
            "everything:error",
            "Everything 查询失败",
            &format!("{}（请确认 Everything 正在运行且已开启 IPC）", err),
        )
    }

    fn notice(id: &str, title: &str, subtitle: &str) -> SearchResult {
        SearchResult {
            id: id.to_string(),
            plugin_id: "everything",
            title: title.to_string(),
            subtitle: subtitle.to_string(),
            icon: IconKey::BuiltIn(BuiltInIcon::Info),
            score: EXCLUSIVE_BASE_SCORE,
            matched_indices: Vec::new(),
            require_confirm: false,
            primary_action: ResultAction::Noop,
            secondary_actions: Vec::new(),
        }
    }
}

impl Default for EverythingPlugin {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, path: &str, is_folder: bool, size: Option<u64>) -> EverythingItem {
        let full_path = if path.is_empty() {
            name.to_string()
        } else {
            format!("{}\\{}", path, name)
        };
        EverythingItem {
            name: name.to_string(),
            path: path.to_string(),
            full_path,
            is_folder,
            size,
        }
    }

    #[test]
    fn formats_file_sizes() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(1024), "1.0 KB");
        assert_eq!(format_file_size(1536), "1.5 KB");
        assert_eq!(format_file_size(1_258_291), "1.2 MB");
        assert_eq!(format_file_size(3 * 1024 * 1024 * 1024), "3.0 GB");
        assert_eq!(format_file_size(200 * 1024), "200 KB");
    }

    #[test]
    fn maps_file_item_to_result() {
        let it = item("report.pdf", r"D:\Docs", false, Some(1_258_291));
        let r = EverythingPlugin::item_to_result(it, 0, true);

        assert_eq!(r.id, r"file:d:\docs\report.pdf");
        assert_eq!(r.plugin_id, "everything");
        assert_eq!(r.title, "report.pdf");
        assert_eq!(r.subtitle, r"D:\Docs · 1.2 MB");
        assert_eq!(r.icon, IconKey::FilePath(r"D:\Docs\report.pdf".to_string()));
        assert_eq!(r.score, 900);
        match &r.primary_action {
            ResultAction::Launch {
                target,
                args,
                working_dir,
                as_admin,
            } => {
                assert_eq!(target, r"D:\Docs\report.pdf");
                assert!(args.is_none());
                assert_eq!(working_dir.as_deref(), Some(r"D:\Docs"));
                assert!(!as_admin);
            }
            other => panic!("主动作应为 Launch，实际为 {:?}", other),
        }
        assert_eq!(r.secondary_actions.len(), 2);
        assert_eq!(r.secondary_actions[0].shortcut_hint, "Ctrl+O");
        assert!(matches!(
            r.secondary_actions[0].action,
            ResultAction::RevealInExplorer { .. }
        ));
        assert_eq!(r.secondary_actions[1].shortcut_hint, "Ctrl+C");
        assert!(matches!(
            r.secondary_actions[1].action,
            ResultAction::CopyText { .. }
        ));
    }

    #[test]
    fn maps_folder_item_and_scores() {
        let it = item("Tools", r"D:\", true, None);
        let r = EverythingPlugin::item_to_result(it, 2, false);
        assert_eq!(r.subtitle, r"D:\ · 文件夹");
        // 全局混排：350 - 2 * 10
        assert_eq!(r.score, 330);

        let it2 = item("a.txt", r"D:\", false, None);
        let r2 = EverythingPlugin::item_to_result(it2, 1, true);
        assert_eq!(r2.score, 890);
        assert_eq!(r2.subtitle, r"D:\");
    }

    #[test]
    fn not_running_degrades_silently_in_global_mode() {
        let results =
            EverythingPlugin::results_from_query(Err(EverythingError::NotRunning), 10, false);
        assert!(results.is_empty());
    }

    #[test]
    fn not_running_shows_notice_in_exclusive_mode() {
        let results =
            EverythingPlugin::results_from_query(Err(EverythingError::NotRunning), 10, true);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Everything 未运行");
        assert_eq!(results[0].icon, IconKey::BuiltIn(BuiltInIcon::Info));
        assert_eq!(results[0].primary_action, ResultAction::Noop);
        assert!(results[0].subtitle.contains("IPC"));
    }

    #[test]
    fn other_errors_degrade_silently_in_global_mode() {
        let results =
            EverythingPlugin::results_from_query(Err(EverythingError::Timeout), 10, false);
        assert!(results.is_empty());

        let exclusive =
            EverythingPlugin::results_from_query(Err(EverythingError::Timeout), 10, true);
        assert_eq!(exclusive.len(), 1);
        assert_eq!(exclusive[0].title, "Everything 查询失败");
    }

    #[test]
    fn ok_results_are_ranked_and_truncated() {
        let items = vec![
            item("a.txt", r"D:\Docs", false, Some(1024)),
            item("b.txt", r"D:\Docs", false, Some(2048)),
            item("c.txt", r"D:\Docs", false, Some(4096)),
        ];
        let results = EverythingPlugin::results_from_query(Ok(items), 2, true);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].score, 900);
        assert_eq!(results[1].score, 890);
    }
}
