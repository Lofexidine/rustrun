use crate::core::model::IconKey;
use lru::LruCache;
use std::num::NonZeroUsize;
use std::sync::Arc;

/// 预乘 Alpha 的 BGRA32 位图数据（直接适配 Direct2D `DXGI_FORMAT_B8G8R8A8_UNORM`）
#[derive(Debug, Clone)]
pub struct IconBitmapData {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// 有界 LRU 图标缓存，严格限制图标内存占用
pub struct IconCache {
    cache: LruCache<IconKey, Arc<IconBitmapData>>,
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        let cap = NonZeroUsize::new(capacity.max(16)).unwrap();
        Self {
            cache: LruCache::new(cap),
        }
    }

    pub fn get(&mut self, key: &IconKey) -> Option<Arc<IconBitmapData>> {
        self.cache.get(key).cloned()
    }

    pub fn insert(&mut self, key: IconKey, data: IconBitmapData) -> Arc<IconBitmapData> {
        let arc = Arc::new(data);
        self.cache.put(key, arc.clone());
        arc
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }
}

/// 从本地文件路径/可执行文件/目录提取指定尺寸的 BGRA32 图标位图
pub fn extract_icon_bgra(_path: &str, _size: u32) -> Option<IconBitmapData> {
    None
}
