use crate::config::ThemeMode;

/// Direct2D 渲染色板（RGBA 归一化浮点 `[r, g, b, a]`）
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub dark: bool,
    pub window_bg: [f32; 4],
    pub border: [f32; 4],
    pub input_bg: [f32; 4],
    pub text_primary: [f32; 4],
    pub text_secondary: [f32; 4],
    pub text_highlight: [f32; 4],
    pub row_selected_bg: [f32; 4],
    pub row_hover_bg: [f32; 4],
    pub accent: [f32; 4],
    pub divider: [f32; 4],
    pub badge_bg: [f32; 4],
}

/// 检测 Windows 当前应用主题是否为深色模式
pub fn is_system_dark_mode() -> bool {
    use windows::{core::w, Win32::System::Registry::*};
    let mut light = 0u32;
    let mut bytes = 4;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::addr_of_mut!(light).cast()),
            Some(&mut bytes),
        )
    };
    status.is_err() || bytes != 4 || light == 0
}

/// 根据配置与系统主题解析 Direct2D 色板
pub fn resolve_palette(mode: &ThemeMode) -> ThemePalette {
    let dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => is_system_dark_mode(),
    };
    if dark {
        ThemePalette {
            dark: true,
            window_bg: [0.11, 0.11, 0.13, 0.88],
            border: [1.0, 1.0, 1.0, 0.12],
            input_bg: [1.0, 1.0, 1.0, 0.04],
            text_primary: [0.96, 0.96, 0.98, 1.0],
            text_secondary: [0.68, 0.70, 0.74, 1.0],
            text_highlight: [0.38, 0.74, 1.0, 1.0],
            row_selected_bg: [1.0, 1.0, 1.0, 0.10],
            row_hover_bg: [1.0, 1.0, 1.0, 0.05],
            accent: [0.24, 0.62, 1.0, 1.0],
            divider: [1.0, 1.0, 1.0, 0.09],
            badge_bg: [1.0, 1.0, 1.0, 0.08],
        }
    } else {
        ThemePalette {
            dark: false,
            window_bg: [0.97, 0.97, 0.98, 0.92],
            border: [0.0, 0.0, 0.0, 0.10],
            input_bg: [0.0, 0.0, 0.0, 0.03],
            text_primary: [0.10, 0.11, 0.14, 1.0],
            text_secondary: [0.40, 0.43, 0.48, 1.0],
            text_highlight: [0.0, 0.40, 0.82, 1.0],
            row_selected_bg: [0.0, 0.40, 0.82, 0.11],
            row_hover_bg: [0.0, 0.0, 0.0, 0.04],
            accent: [0.0, 0.45, 0.88, 1.0],
            divider: [0.0, 0.0, 0.0, 0.08],
            badge_bg: [0.0, 0.0, 0.0, 0.06],
        }
    }
}

/// 为 Win32 窗口应用深浅色沉浸式标题栏、Win11 圆角与 Acrylic/Mica 背景（Win10 自动降级）
pub fn apply_window_backdrop(hwnd: isize, dark: bool) {
    use windows::Win32::{Foundation::HWND, Graphics::Dwm::*};
    // 各属性独立尝试，旧系统不支持圆角或背景时仍可设置标题栏。
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark)),
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0),
        (DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0),
    ] {
        unsafe {
            let _ =
                DwmSetWindowAttribute(HWND(hwnd as _), attr, std::ptr::addr_of!(value).cast(), 4);
        }
    }
}
