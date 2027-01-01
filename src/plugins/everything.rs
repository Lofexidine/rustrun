use crate::core::model::SearchResult;
use crate::everything::ipc::{EverythingClient, EverythingItem};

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
        let _ = (client, query, max_results, exclusive);
        Vec::new()
    }

    /// 将单条 EverythingItem 映射为 SearchResult
    pub fn item_to_result(item: EverythingItem, rank: usize, exclusive: bool) -> SearchResult {
        let _ = (item, rank, exclusive);
        unimplemented!("待 Worker 实现")
    }
}

impl Default for EverythingPlugin {
    fn default() -> Self {
        Self::new()
    }
}
