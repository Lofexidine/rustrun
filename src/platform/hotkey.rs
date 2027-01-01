/// Win32 全局热键规格（modifiers 为 MOD_ALT/MOD_CONTROL/MOD_SHIFT/MOD_WIN 组合，vk 为虚拟键码）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeySpec {
    pub modifiers: u32,
    pub vk: u32,
}

/// 将字符串（如 `"Alt+Space"`, `"Ctrl+Shift+P"`）解析为 `HotkeySpec`
pub fn parse_hotkey(_spec: &str) -> Option<HotkeySpec> {
    None
}

/// 将 `HotkeySpec` 格式化为可读字符串（如 `"Alt+Space"`）
pub fn format_hotkey(_spec: HotkeySpec) -> String {
    String::new()
}

/// 将 `msctls_hotkey32` 控件返回的 16 位值转为 `HotkeySpec`
pub fn from_hotkey_control_word(_word: u16) -> Option<HotkeySpec> {
    None
}

/// 将 `HotkeySpec` 转为 `msctls_hotkey32` 控件可识别的 16 位值
pub fn to_hotkey_control_word(_spec: HotkeySpec) -> u16 {
    0
}

/// 为指定窗口注册全局热键
pub fn register_global_hotkey(_hwnd: isize, _id: i32, _spec: HotkeySpec) -> Result<(), String> {
    Err("未实现".into())
}

/// 注销全局热键
pub fn unregister_global_hotkey(_hwnd: isize, _id: i32) {}
