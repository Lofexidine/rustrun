/// 系统托盘菜单命令 ID 常量
pub const IDM_TRAY_OPEN: u32 = 40001;
pub const IDM_TRAY_SETTINGS: u32 = 40002;
pub const IDM_TRAY_REBUILD_INDEX: u32 = 40003;
pub const IDM_TRAY_OPEN_CONFIG: u32 = 40004;
pub const IDM_TRAY_AUTOSTART: u32 = 40005;
pub const IDM_TRAY_EXIT: u32 = 40006;

/// 系统托盘管理器
pub struct TrayIcon {
    _hwnd: isize,
}

impl TrayIcon {
    pub fn create(hwnd: isize, _callback_msg: u32) -> Result<Self, String> {
        Ok(Self { _hwnd: hwnd })
    }

    pub fn show_context_menu(&self, _autostart_checked: bool) {}
}

impl Drop for TrayIcon {
    fn drop(&mut self) {}
}
