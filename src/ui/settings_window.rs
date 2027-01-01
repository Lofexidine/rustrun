use crate::config::{AppConfig, AppPaths};

/// 打开原生 Win32 ComCtl32 v6 多标签设置窗口（按需创建，关闭即销毁释放内存）
/// 若用户点击“保存并应用”则返回 `Some(updated_config)`，否则返回 `None`
pub fn show_settings_dialog(
    _owner_hwnd: isize,
    _current: &AppConfig,
    _paths: &AppPaths,
    _indexed_count: usize,
) -> Option<AppConfig> {
    None
}
