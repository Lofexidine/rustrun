pub mod app_entry;
pub mod pe_meta;
pub mod portable;
pub mod sources;

use crate::config::{AppConfig, AppPaths};
use crate::everything::ipc::EverythingClient;
use app_entry::{AppEntry, IndexedApp};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// 应用与绿色软件内存索引库
#[derive(Debug, Default)]
pub struct AppCatalog {
    pub items: Vec<IndexedApp>,
}

impl AppCatalog {
    /// 启动时秒级加载本地索引缓存
    pub fn load_cache(paths: &AppPaths) -> Self {
        let entries = fs::read_to_string(&paths.index_cache_file)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<AppEntry>>(&s).ok())
            .unwrap_or_default();
        Self::from_entries(entries)
    }

    pub fn from_entries(entries: Vec<AppEntry>) -> Self {
        let items = entries.into_iter().map(IndexedApp::from_entry).collect();
        Self { items }
    }

    /// 完整重建本地应用 + 绿色软件索引并回写磁盘缓存
    pub fn rebuild(config: &AppConfig, paths: &AppPaths) -> Self {
        let mut collected: Vec<AppEntry> = Vec::new();

        // 1. 扫描常规 Windows 应用入口（开始菜单、桌面、UWP、App Paths、Scoop/Winget）
        collected.extend(sources::scan_standard_sources());

        // 2. 扫描用户自定义绿色软件目录
        collected.extend(portable::scan_custom_dirs(&config.portable));

        // 3. 若启用且 Everything 在线，利用 Everything 辅助发现非系统盘绿色 .exe
        if config.portable.use_everything_discovery {
            let client = EverythingClient::new(&config.everything.instance);
            if client.is_available() {
                collected.extend(portable::discover_via_everything(&client, &config.portable));
            }
        }

        // 4. 智能去重合并（同一目标 exe 保留更丰富的名称、别名与更高优先级来源）
        let merged = deduplicate_entries(collected);

        // 5. 持久化轻量缓存，确保下次启动零延迟
        let _ = paths.ensure_dirs();
        if let Ok(json) = serde_json::to_string(&merged) {
            let _ = fs::write(&paths.index_cache_file, json);
        }

        Self::from_entries(merged)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

/// 按规范化目标路径（或 UWP AUMID）去重合并条目
pub fn deduplicate_entries(entries: Vec<AppEntry>) -> Vec<AppEntry> {
    let mut map: HashMap<String, AppEntry> = HashMap::with_capacity(entries.len());

    for entry in entries {
        let key = normalize_dedup_key(&entry);
        match map.get_mut(&key) {
            None => {
                map.insert(key, entry);
            }
            Some(existing) => {
                // 合并别名与描述，保留来源优先级更高的主体信息
                if entry.base_priority > existing.base_priority {
                    let mut aliases = existing.aliases.clone();
                    if !existing.name.eq_ignore_ascii_case(&entry.name) {
                        aliases.push(existing.name.clone());
                    }
                    for a in &entry.aliases {
                        if !aliases.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                            aliases.push(a.clone());
                        }
                    }
                    let mut winner = entry;
                    winner.aliases = aliases;
                    if winner.description.is_empty() && !existing.description.is_empty() {
                        winner.description = existing.description.clone();
                    }
                    *existing = winner;
                } else {
                    if !entry.name.eq_ignore_ascii_case(&existing.name)
                        && !existing
                            .aliases
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(&entry.name))
                    {
                        existing.aliases.push(entry.name);
                    }
                    for a in entry.aliases {
                        if !existing.aliases.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                            existing.aliases.push(a);
                        }
                    }
                    if existing.description.is_empty() && !entry.description.is_empty() {
                        existing.description = entry.description;
                    }
                }
            }
        }
    }

    let mut out: Vec<AppEntry> = map.into_values().collect();
    out.sort_by(|a, b| {
        b.base_priority
            .cmp(&a.base_priority)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn normalize_dedup_key(entry: &AppEntry) -> String {
    if let Some(aumid) = &entry.uwp_aumid {
        return format!("uwp:{}", aumid.to_ascii_lowercase());
    }
    let normalized = Path::new(&entry.target_path)
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    if let Some(args) = &entry.args {
        if !args.trim().is_empty() {
            return format!("{}|{}", normalized, args.trim().to_ascii_lowercase());
        }
    }
    normalized
}
