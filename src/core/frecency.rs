use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EntryStats {
    count: u32,
    last_used_secs: u64,
}

/// Frecency（频次 + 时间衰减）记忆存储，用于让高频使用的应用与绿色软件优先置顶
#[derive(Debug, Default)]
pub struct FrecencyStore {
    entries: HashMap<String, EntryStats>,
    file_path: Option<PathBuf>,
}

impl FrecencyStore {
    pub fn load(path: &Path) -> Self {
        let mut entries = fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<HashMap<String, EntryStats>>(&s).ok())
            .unwrap_or_default();
        // 旧版使用完整 Shell 命令作为键。下次保存时一并移除旧记录。
        entries.retain(|id, _| !id.starts_with("shell:"));
        Self {
            entries,
            file_path: Some(path.to_path_buf()),
        }
    }

    /// 记录一次成功启动并持久化
    pub fn record_use(&mut self, id: &str) {
        if id.starts_with("shell:") {
            return;
        }
        let now = now_secs();
        let entry = self.entries.entry(id.to_string()).or_insert(EntryStats {
            count: 0,
            last_used_secs: now,
        });
        entry.count = entry.count.saturating_add(1);
        entry.last_used_secs = now;

        // 限制历史表上限以控制内存
        if self.entries.len() > 2000 {
            if let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used_secs)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&oldest_key);
            }
        }
        self.save();
    }

    /// 计算条目的历史加权分（范围 0 ~ 320）
    pub fn boost_score(&self, id: &str) -> i32 {
        let Some(stats) = self.entries.get(id) else {
            return 0;
        };
        let age_hours = now_secs().saturating_sub(stats.last_used_secs) as f64 / 3600.0;
        // 半衰期约 7 天，兼顾最近使用与长期习惯
        let recency = 1.0 / (1.0 + age_hours / 168.0);
        let freq = ((stats.count as f64) + 1.0).ln() * 65.0;
        ((freq + 60.0) * (0.4 + 0.6 * recency)).min(320.0) as i32
    }

    pub fn save(&self) {
        let Some(path) = &self.file_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&self.entries) {
            let _ = fs::write(path, json);
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_history_is_neither_loaded_nor_saved() {
        let path =
            std::env::temp_dir().join(format!("rustrun-history-{}.json", std::process::id()));
        fs::write(
            &path,
            r#"{"shell:old command":{"count":1,"last_used_secs":1},"app:keep":{"count":2,"last_used_secs":1}}"#,
        )
        .unwrap();
        let mut store = FrecencyStore::load(&path);
        assert_eq!(store.entries.len(), 1);
        store.record_use("shell:new command");
        store.record_use("shell:run");
        store.record_use("app:keep");
        let saved = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(!saved.contains("shell:"));
        assert_eq!(store.entries["app:keep"].count, 3);
    }
}
