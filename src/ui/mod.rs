pub mod launcher_window;
pub mod renderer;
pub mod settings_window;
pub mod tray;

use crate::config::AppConfig;
use crate::core::model::{IconKey, SearchResult};
use crate::platform::icon_cache::IconBitmapData;
use std::sync::Arc;

/// UI 线程发送给后台工作线程的指令
#[derive(Debug)]
pub enum WorkerCommand {
    /// 发起防抖后的 Everything 异步查询
    QueryEverything {
        seq: u64,
        query: String,
        max_results: usize,
        exclusive: bool,
        instance: String,
    },
    /// 请求后台提取某个图标键对应的 32x32 BGRA 位图
    RequestIcon { key: IconKey },
    /// 请求后台全量重建应用与绿色软件索引
    RebuildIndex { config: AppConfig },
    /// 关闭工作线程
    Shutdown,
}

/// 后台工作线程发回 UI 线程的事件（通过 PostMessageW 触发消费）
#[derive(Debug)]
pub enum WorkerEvent {
    EverythingResults {
        seq: u64,
        exclusive: bool,
        results: Vec<SearchResult>,
    },
    IconReady {
        key: IconKey,
        bitmap: Arc<IconBitmapData>,
    },
    IndexRebuilt {
        catalog: crate::indexer::AppCatalog,
    },
}
