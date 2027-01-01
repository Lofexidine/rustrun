/// 查询当前用户注册表是否已开启 RustRun 开机自启
pub fn is_autostart_enabled() -> bool {
    false
}

/// 设置或取消当前用户的开机自启项（HKCU\Software\Microsoft\Windows\CurrentVersion\Run）
pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("未实现".into())
}
