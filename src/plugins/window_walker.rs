use crate::config::AppConfig;
use crate::core::model::{
    BuiltInIcon, IconKey, ResultAction, SearchResult, SecondaryAction,
};
use crate::core::pinyin::{PinyinIndex, PreparedQuery};
use crate::plugins::{Plugin, QueryContext};

/// 枚举得到的单个可见顶层窗口
#[derive(Debug, Clone)]
struct WindowInfo {
    /// HWND 原始值
    hwnd: isize,
    /// 窗口标题
    title: String,
    /// 进程可执行文件名（如 notepad.exe）
    process_name: String,
    /// 进程完整可执行路径（用于副标题与 `IconKey::FilePath`）
    process_path: String,
}

/// Windows 平台窗口枚举与进程信息查询实现
#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::collections::HashMap;

    use windows::core::BOOL;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
    };

    use super::WindowInfo;

    /// 回调期间的中间窗口信息（尚未查询进程路径）
    pub struct RawWindow {
        pub hwnd: isize,
        pub title: String,
        pub pid: u32,
    }

    /// 进程名称与完整路径
    pub struct ProcessInfo {
        pub name: String,
        pub path: String,
    }

    /// 判断并提取单个窗口的标题与进程号（过滤不可见/工具窗/Cloaked UWP/自身）
    unsafe fn inspect_window(hwnd: HWND) -> Option<RawWindow> {
        if hwnd.0.is_null() {
            return None;
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return None;
        }

        // 排除带 WS_EX_TOOLWINDOW 的悬浮工具窗
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        if (ex_style & WS_EX_TOOLWINDOW.0 as i32) != 0 {
            return None;
        }

        // 排除被 DWM Cloaked 的 UWP 后台占位窗口
        let mut cloaked: u32 = 0;
        let cloaked_ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok();
        if cloaked_ok && cloaked != 0 {
            return None;
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }

        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return None;
        }
        let mut buf = vec![0u16; title_len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return None;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize]);
        let title = title.trim().to_string();
        if title.is_empty() {
            return None;
        }

        Some(RawWindow {
            hwnd: hwnd.0 as isize,
            title,
            pid,
        })
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<RawWindow>);
        if let Some(info) = inspect_window(hwnd) {
            list.push(info);
        }
        // 始终返回 TRUE 继续枚举
        BOOL(1)
    }

    /// 枚举所有可见顶层窗口（按 Z 序遍历）
    pub fn enumerate_raw_windows() -> Vec<RawWindow> {
        let mut list: Vec<RawWindow> = Vec::new();
        unsafe {
            let ptr = &mut list as *mut Vec<RawWindow> as isize;
            let _ = EnumWindows(Some(enum_proc), LPARAM(ptr));
        }
        list
    }

    /// 通过 PID 查询进程名与完整可执行路径
    pub fn query_process_info(pid: u32) -> Option<ProcessInfo> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            let result = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut size,
            );
            let _ = CloseHandle(handle);
            result.ok()?;

            let path = String::from_utf16_lossy(&buf[..size as usize]);
            if path.is_empty() {
                return None;
            }
            let name = std::path::Path::new(&path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            Some(ProcessInfo { name, path })
        }
    }

    /// 将原始窗口信息补全进程名与路径（同一 PID 仅查询一次）
    pub fn collect_windows() -> Vec<WindowInfo> {
        let raw_list = enumerate_raw_windows();
        let mut cache: HashMap<u32, (String, String)> = HashMap::new();
        let mut windows = Vec::with_capacity(raw_list.len());
        for raw in raw_list {
            let (process_name, process_path) = cache
                .entry(raw.pid)
                .or_insert_with(|| match query_process_info(raw.pid) {
                    Some(info) => (info.name, info.path),
                    None => (String::new(), String::new()),
                })
                .clone();
            windows.push(WindowInfo {
                hwnd: raw.hwnd,
                title: raw.title,
                process_name,
                process_path,
            });
        }
        windows
    }
}

/// 非 Windows 平台优雅降级：不枚举任何窗口
#[cfg(not(windows))]
mod win {
    use super::WindowInfo;

    pub fn collect_windows() -> Vec<WindowInfo> {
        Vec::new()
    }
}

/// 解析专属前缀（如 `w`、`w 查询词`）；不匹配时返回 None
///
/// - 仅输入前缀（或前缀后全为空白）返回 `Some("")`，表示显示全部窗口
/// - 前缀后紧跟空白再跟查询词返回 `Some(查询词)`
/// - 字母数字前缀后直接连接其他字符（如 `whatsapp`）不算触发
fn parse_prefix<'a>(trimmed: &'a str, prefix_cfg: &str) -> Option<&'a str> {
    // 单独输入前缀时也允许在全局结果中列出全部窗口。
    if crate::core::prefix::strip_prefix_ci(trimmed, prefix_cfg) == Some("") {
        return Some("");
    }
    crate::core::prefix::exclusive_prefix(trimmed, prefix_cfg)
}

/// 打开窗口切换插件（Window Walker：实时枚举顶层窗口，支持中文标题拼音与进程名匹配）
pub struct WindowWalkerPlugin {
    #[cfg(test)]
    test_window: Option<WindowInfo>,
}

impl WindowWalkerPlugin {
    pub fn new() -> Self {
        Self {
            #[cfg(test)]
            test_window: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_window(title: &str) -> Self {
        Self {
            test_window: Some(WindowInfo {
                hwnd: 42,
                title: title.into(),
                process_name: String::new(),
                process_path: String::new(),
            }),
        }
    }

    /// 对单个窗口执行标题/进程名匹配，返回 `(匹配分, 标题命中下标)`
    fn match_window(window: &WindowInfo, query: &PreparedQuery) -> Option<(i32, Vec<usize>)> {
        let mut best: Option<(i32, Vec<usize>)> = None;

        if let Some(m) = PinyinIndex::new(&window.title).match_prepared(query) {
            best = Some((m.score, m.matched_indices));
        }

        if !window.process_name.is_empty() {
            if let Some(m) = PinyinIndex::new(&window.process_name).match_prepared(query) {
                // 进程名命中略低于标题命中
                let score = m.score - 30;
                if best.as_ref().map_or(true, |(best_score, _)| score > *best_score) {
                    best = Some((score, Vec::new()));
                }
            }
        }
        best
    }

    fn build_result(
        window: &WindowInfo,
        score: i32,
        matched_indices: Vec<usize>,
    ) -> SearchResult {
        let display_name = if window.process_name.is_empty() {
            "未知进程".to_string()
        } else {
            window.process_name.clone()
        };
        let subtitle = if window.process_path.is_empty() {
            display_name
        } else {
            format!("{} · {}", display_name, window.process_path)
        };
        let icon = if window.process_path.is_empty() {
            IconKey::BuiltIn(BuiltInIcon::Window)
        } else {
            IconKey::FilePath(window.process_path.clone())
        };

        SearchResult {
            id: format!("window:{}", window.hwnd),
            plugin_id: "window_walker",
            title: window.title.clone(),
            subtitle,
            icon,
            score,
            matched_indices,
            require_confirm: false,
            primary_action: ResultAction::ActivateWindow { hwnd: window.hwnd },
            secondary_actions: vec![SecondaryAction {
                label: "关闭窗口".to_string(),
                shortcut_hint: "Ctrl+W",
                action: ResultAction::CloseWindow { hwnd: window.hwnd },
            }],
        }
    }
}

impl Default for WindowWalkerPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for WindowWalkerPlugin {
    fn id(&self) -> &'static str {
        "window_walker"
    }

    fn name(&self) -> &'static str {
        "窗口切换"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.window_walker_enabled
    }

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        let trimmed = ctx.trimmed.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        let prefix_match = parse_prefix(trimmed, &ctx.config.plugins.window_walker_prefix);
        let (query_text, prefix_mode) = match prefix_match {
            Some(rest) => (rest, true),
            None => (trimmed, false),
        };

        // 前缀模式下仅输入 `w` 显示全部打开窗口；其余情况按查询词过滤
        let show_all = prefix_mode && query_text.is_empty();
        if !show_all && query_text.is_empty() {
            return Vec::new();
        }

        #[cfg(test)]
        let windows = match &self.test_window {
            Some(window) => vec![window.clone()],
            None => win::collect_windows(),
        };
        #[cfg(not(test))]
        let windows = win::collect_windows();
        if windows.is_empty() {
            return Vec::new();
        }

        let prepared = PreparedQuery::new(query_text);
        let base_score = if prefix_mode { 880 } else { 620 };
        let mut results = Vec::new();
        for window in &windows {
            if show_all {
                results.push(Self::build_result(window, base_score, Vec::new()));
                continue;
            }
            let Some((match_score, matched_indices)) = Self::match_window(window, &prepared)
            else {
                continue;
            };
            results.push(Self::build_result(
                window,
                base_score + match_score,
                matched_indices,
            ));
        }

        // 稳定排序：同分窗口保持系统 Z 序
        results.sort_by(|a, b| b.score.cmp(&a.score));
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frecency::FrecencyStore;
    use crate::indexer::AppCatalog;

    fn query_windows(input: &str, prefix: &str) -> Vec<SearchResult> {
        let mut cfg = AppConfig::default();
        cfg.plugins.window_walker_prefix = prefix.to_string();
        let catalog = AppCatalog::default();
        let frecency = FrecencyStore::default();
        let ctx = QueryContext {
            raw: input,
            trimmed: input.trim(),
            config: &cfg,
            catalog: &catalog,
            frecency: &frecency,
        };
        WindowWalkerPlugin::new().query(&ctx)
    }

    #[test]
    fn prefix_parser_rules() {
        assert_eq!(parse_prefix("w", "w"), Some(""));
        assert_eq!(parse_prefix("w note", "w"), Some("note"));
        assert_eq!(parse_prefix("W   Visual Studio", "w"), Some("Visual Studio"));
        assert_eq!(parse_prefix("whatsapp", "w"), None);
        assert_eq!(parse_prefix("window", "w"), None);
        assert_eq!(parse_prefix("ww", "ww"), Some(""));
        assert_eq!(parse_prefix("ww chrome", "ww"), Some("chrome"));
        assert_eq!(parse_prefix("w", ""), None);
        assert_eq!(parse_prefix("w", "  "), None);
        // 前缀后无空白但精确结束仍应命中
        assert_eq!(parse_prefix("note", "note"), Some(""));
        assert_eq!(parse_prefix("notepad", "note"), None);
    }

    #[test]
    fn empty_query_returns_nothing() {
        assert!(query_windows("", "w").is_empty());
        assert!(query_windows("   ", "w").is_empty());
    }

    #[test]
    fn prefix_mode_results_have_expected_actions() {
        // 不同测试机上打开的窗口数量不确定，仅在存在结果时校验字段
        let results = query_windows("w", "w");
        for r in &results {
            assert_eq!(r.plugin_id, "window_walker");
            assert!(!r.title.is_empty());
            match r.primary_action {
                ResultAction::ActivateWindow { hwnd } => {
                    assert_eq!(r.id, format!("window:{}", hwnd));
                    let close = r
                        .secondary_actions
                        .iter()
                        .find(|s| matches!(s.action, ResultAction::CloseWindow { .. }))
                        .expect("应包含关闭窗口辅助动作");
                    assert_eq!(close.shortcut_hint, "Ctrl+W");
                    assert_eq!(close.action, ResultAction::CloseWindow { hwnd });
                }
                ref other => panic!("主动作应为 ActivateWindow，实际为 {:?}", other),
            }
            // 图标要么是进程路径图标，要么是窗口内置图标
            match &r.icon {
                IconKey::FilePath(p) => assert!(!p.is_empty()),
                IconKey::BuiltIn(BuiltInIcon::Window) => {}
                other => panic!("窗口图标类型不正确: {:?}", other),
            }
        }
    }

    #[test]
    fn global_and_prefix_queries_do_not_panic() {
        let _ = query_windows("chrome", "w");
        let _ = query_windows("w chrome", "w");
        let _ = query_windows("不存在的窗口标题xyz", "w");
        assert!(query_windows("w 不存在的窗口标题xyz", "w").is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_returns_empty() {
        assert!(query_windows("w", "w").is_empty());
        assert!(query_windows("anything", "w").is_empty());
    }
}
