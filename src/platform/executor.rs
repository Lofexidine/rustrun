use crate::core::model::ResultAction;

/// 执行搜索结果的对应动作（启动应用、管理员提权、UWP、资源管理器定位、剪贴板、URL、系统命令、窗口操作等）
pub fn execute_action(_action: &ResultAction) -> Result<(), String> {
    Err("未实现".into())
}

/// 将 UTF-8 文本写入 Windows 系统剪贴板
pub fn copy_to_clipboard(_text: &str) -> Result<(), String> {
    Err("未实现".into())
}

/// 隐藏窗口后执行轻度工作集裁剪，帮助稳定后台 10-30 MB 内存占用
pub fn trim_working_set() {}
