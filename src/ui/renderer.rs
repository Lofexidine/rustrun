use crate::core::model::{IconKey, SearchResult};
use crate::platform::icon_cache::IconBitmapData;
use crate::platform::theme::ThemePalette;
use std::collections::HashMap;
use std::sync::Arc;

/// Direct2D + DirectWrite 浮窗渲染器接口
pub struct LauncherRenderer;

/// 渲染帧快照参数
pub struct RenderFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub dpi_scale: f32,
    pub query: &'a str,
    pub results: &'a [SearchResult],
    pub selected_index: usize,
    pub hover_index: Option<usize>,
    pub confirm_pending_id: Option<&'a str>,
    pub status_hint: &'a str,
    pub palette: &'a ThemePalette,
    pub icons: &'a HashMap<IconKey, Arc<IconBitmapData>>,
}

impl LauncherRenderer {
    pub fn new(_hwnd: isize) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn resize(&mut self, _width: u32, _height: u32) {}

    pub fn render(&mut self, _frame: &RenderFrame<'_>) -> Result<(), String> {
        Ok(())
    }

    /// 隐藏窗口时释放可重建的后台渲染表面与位图缓存以降低常驻内存
    pub fn release_transient_resources(&mut self) {}
}
