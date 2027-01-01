use crate::{
    config::{AppConfig, AppPaths, ThemeMode, WebShortcut},
    platform::{hotkey, theme},
};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

const COMMAND: u32 = WM_APP + 100;
const PAGE: u32 = WM_APP + 101;
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let msg = match m {
        WM_CLOSE => (COMMAND, WPARAM(2)),
        WM_COMMAND => (COMMAND, WPARAM(w.0 & 65535)),
        WM_NOTIFY if l.0 != 0 && (*(l.0 as *const NMHDR)).code == TCN_SELCHANGE => {
            (PAGE, WPARAM(0))
        }
        _ => return DefWindowProcW(h, m, w, l),
    };
    let _ = PostMessageW(Some(h), msg.0, msg.1, LPARAM(0));
    LRESULT(0)
}
unsafe fn folder(owner: HWND) -> windows::core::Result<String> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
    dialog.Show(Some(owner))?;
    let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let result = path.to_string();
    CoTaskMemFree(Some(path.0.cast()));
    Ok(result?)
}
pub(super) unsafe fn value(h: HWND) -> String {
    let mut buf = vec![0; GetWindowTextLengthW(h) as usize + 1];
    let n = GetWindowTextW(h, &mut buf);
    String::from_utf16_lossy(&buf[..n as usize])
}
fn csv(s: String) -> Vec<String> {
    s.split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}
unsafe fn send(h: HWND, m: u32, n: usize, l: isize) -> isize {
    SendMessageW(h, m, Some(WPARAM(n)), Some(LPARAM(l))).0
}
unsafe fn add(h: HWND, m: u32, s: &str) {
    send(h, m, 0, HSTRING::from(s).as_ptr() as _);
}
struct Dialog {
    h: HWND,
    font: HFONT,
    scale: f32,
    groups: [Vec<HWND>; 4],
}
impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.h);
            let _ = DeleteObject(self.font.into());
        }
    }
}
impl Dialog {
    unsafe fn build(&mut self, c: &mut AppConfig, count: usize) -> Option<()> {
        let h = self.h;
        let px = |n: i32| (n as f32 * self.scale).round() as i32;
        let mut control = |page: usize,
                           id: usize,
                           class: PCWSTR,
                           s: &str,
                           style: u32,
                           x,
                           y,
                           width,
                           height|
         -> Option<HWND> {
            let child = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                &HSTRING::from(s),
                WS_CHILD
                    | WINDOW_STYLE(style)
                    | if page >= 4 || page == 0 {
                        WS_VISIBLE
                    } else {
                        WINDOW_STYLE(0)
                    },
                px(x),
                px(y),
                px(width),
                px(height),
                Some(h),
                Some(HMENU(id as _)),
                None,
                None,
            )
            .ok()?;
            send(child, WM_SETFONT, self.font.0 as _, 0);
            if page < 4 {
                self.groups[page].push(child);
            }
            Some(child)
        };
        let tab = control(
            4,
            9,
            w!("SysTabControl32"),
            "",
            WS_TABSTOP.0 | WS_CLIPSIBLINGS.0,
            12,
            12,
            566,
            435,
        )?;
        for (i, name) in ["常规", "绿色软件与索引", "Everything", "插件与快捷网址"]
            .iter()
            .enumerate()
        {
            let mut label: Vec<_> = name.encode_utf16().chain([0]).collect();
            let item = TCITEMW {
                mask: TCIF_TEXT,
                pszText: windows::core::PWSTR(label.as_mut_ptr()),
                ..Default::default()
            };
            send(tab, TCM_INSERTITEMW, i, &item as *const _ as _);
        }
        let stop = WS_TABSTOP.0;
        macro_rules! button {
            ($p:expr,$id:expr,$s:expr,$x:expr,$y:expr,$width:expr) => {
                control($p, $id, w!("BUTTON"), $s, stop, $x, $y, $width, 30)?
            };
        }
        macro_rules! check {
            ($p:expr,$s:expr,$v:expr,$x:expr,$y:expr,$width:expr) => {{
                let b = control(
                    $p,
                    0,
                    w!("BUTTON"),
                    $s,
                    stop | BS_AUTOCHECKBOX as u32,
                    $x,
                    $y,
                    $width,
                    26,
                )?;
                send(b, BM_SETCHECK, $v as usize, 0);
                b
            }};
        }
        macro_rules! label {
            ($p:expr,$s:expr,$y:expr) => {
                control($p, 0, w!("STATIC"), $s, 0, 32, $y + 3, 175, 24)?
            };
        }
        macro_rules! edit {
            ($p:expr,$s:expr,$v:expr,$y:expr) => {{
                label!($p, $s, $y);
                control(
                    $p,
                    0,
                    w!("EDIT"),
                    &$v.to_string(),
                    stop | WS_BORDER.0 | ES_AUTOHSCROLL as u32,
                    208,
                    $y,
                    340,
                    26,
                )?
            }};
        }
        let g = &c.general;
        control(
            0,
            0,
            w!("STATIC"),
            &format!("版本 {}", crate::version::VERSION),
            0,
            32,
            319,
            516,
            48,
        )?;
        label!(0, "唤起热键", 76);
        let key = control(
            0,
            10,
            w!("msctls_hotkey32"),
            "",
            stop | WS_BORDER.0,
            208,
            76,
            230,
            28,
        )?;
        let initial = hotkey::parse_hotkey(&g.hotkey)
            .map(hotkey::to_hotkey_control_word)
            .unwrap_or(0);
        send(key, HKM_SETHOTKEY, initial as _, 0);
        let auto = check!(0, "登录 Windows 时自动启动", g.autostart, 32, 125, 400);
        label!(0, "外观主题", 172);
        let mode = control(
            0,
            11,
            w!("COMBOBOX"),
            "",
            stop | CBS_DROPDOWNLIST as u32,
            208,
            172,
            230,
            160,
        )?;
        for s in ["跟随系统", "深色", "浅色"] {
            add(mode, CB_ADDSTRING, s);
        }
        send(
            mode,
            CB_SETCURSEL,
            match g.theme {
                ThemeMode::System => 0,
                ThemeMode::Dark => 1,
                ThemeMode::Light => 2,
            },
            0,
        );
        let max = edit!(0, "最大显示条数", g.max_results, 222);
        let trim = check!(
            0,
            "隐藏时裁剪工作集内存",
            g.trim_memory_on_hide,
            32,
            272,
            380
        );
        let list = stop | WS_BORDER.0 | WS_VSCROLL.0 | LBS_NOINTEGRALHEIGHT as u32;
        let dirs = control(1, 12, w!("LISTBOX"), "", list, 32, 65, 516, 130)?;
        for d in &c.portable.scan_dirs {
            add(dirs, LB_ADDSTRING, d);
        }
        button!(1, 20, "添加目录...", 32, 204, 118);
        button!(1, 21, "移除选中", 160, 204, 110);
        let depth = edit!(1, "扫描最大深度", c.portable.max_depth, 249);
        let discover = check!(
            1,
            "启用 Everything 自动发现绿色软件",
            c.portable.use_everything_discovery,
            32,
            290,
            480
        );
        let exclude = edit!(
            1,
            "排除关键词（逗号分隔）",
            c.portable.exclude_patterns.join(","),
            332
        );
        label!(1, &format!("已索引 {} 项", count), 385);
        let ev = &c.everything;
        let enabled = check!(2, "启用 Everything", ev.enabled, 32, 76, 440);
        let mixed = check!(2, "全局混排模式", ev.global_mixed, 32, 120, 440);
        let prefixes = edit!(2, "独占前缀（逗号分隔）", ev.prefixes.join(","), 172);
        let global = edit!(2, "全局最大条数", ev.global_max_results, 222);
        let exclusive = edit!(2, "独占最大条数", ev.prefix_max_results, 272);
        let instance = edit!(2, "实例名", ev.instance, 322);
        let p = &c.plugins;
        let mut plugins = Vec::new();
        for (i, (name, on)) in [
            ("应用", p.apps_enabled),
            ("计算器", p.calculator_enabled),
            ("单位换算", p.unit_converter_enabled),
            ("系统命令", p.system_cmd_enabled),
            ("窗口切换", p.window_walker_enabled),
            ("Shell", p.shell_enabled),
            ("系统设置", p.win_settings_enabled),
            ("网页搜索", p.web_search_enabled),
        ]
        .into_iter()
        .enumerate()
        {
            plugins.push(check!(
                3,
                name,
                on,
                32 + (i % 4) as i32 * 130,
                58 + (i / 4) as i32 * 32,
                126
            ));
        }
        let web = control(3, 13, w!("LISTBOX"), "", list, 32, 130, 516, 120)?;
        let insert = |s: &WebShortcut| {
            add(
                web,
                LB_ADDSTRING,
                &format!("{}    {}    {}", s.keyword, s.name, s.url_template),
            )
        };
        for s in &c.web_shortcuts {
            insert(s);
        }
        let keyword = edit!(3, "关键词", "", 260);
        let name = edit!(3, "名称", "", 298);
        let url = edit!(3, "URL 模板（用 {q} 搜索）", "", 336);
        button!(3, 22, "添加", 32, 384, 108);
        button!(3, 23, "删除", 148, 384, 108);
        button!(4, 1, "保存并应用", 334, 460, 128);
        button!(4, 2, "取消", 474, 460, 104);
        let checked = |b| send(b, BM_GETCHECK, 0, 0) == 1;
        let warn = |s: &str| {
            MessageBoxW(Some(h), &HSTRING::from(s), w!("RustRun"), MB_ICONWARNING);
        };
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(tab));
        // 局部消息循环也分发主窗口的后台通知，不跨回调借用配置。
        loop {
            let mut msg = MSG::default();
            let code = GetMessageW(&mut msg, None, 0, 0).0;
            if code <= 0 {
                if code == 0 {
                    PostQuitMessage(msg.wParam.0 as _);
                }
                return None;
            }
            if msg.hwnd == h && msg.message == PAGE {
                let idx = send(tab, TCM_GETCURSEL, 0, 0) as usize;
                for (i, group) in self.groups.iter().enumerate() {
                    for &child in group {
                        let _ = ShowWindow(child, if i == idx { SW_SHOWNA } else { SW_HIDE });
                    }
                }
            } else if msg.hwnd == h && msg.message == COMMAND {
                match msg.wParam.0 {
                    2 => return None,
                    20 => {
                        if let Ok(path) = folder(h) {
                            if !c.portable.scan_dirs.contains(&path) {
                                add(dirs, LB_ADDSTRING, &path);
                                c.portable.scan_dirs.push(path);
                            }
                        }
                    }
                    21 => {
                        let i = send(dirs, LB_GETCURSEL, 0, 0) as usize;
                        if i < c.portable.scan_dirs.len() {
                            send(dirs, LB_DELETESTRING, i, 0);
                            c.portable.scan_dirs.remove(i);
                        }
                    }
                    22 => {
                        let entry = WebShortcut {
                            keyword: value(keyword).trim().into(),
                            name: value(name).trim().into(),
                            url_template: value(url).trim().into(),
                        };
                        if entry.keyword.is_empty()
                            || entry.name.is_empty()
                            || entry.url_template.is_empty()
                            || c.web_shortcuts
                                .iter()
                                .any(|s| s.keyword.eq_ignore_ascii_case(&entry.keyword))
                        {
                            warn("请填写完整信息并使用未占用的关键词");
                            continue;
                        }
                        insert(&entry);
                        c.web_shortcuts.push(entry);
                        for b in [keyword, name, url] {
                            let _ = SetWindowTextW(b, w!(""));
                        }
                    }
                    23 => {
                        let i = send(web, LB_GETCURSEL, 0, 0) as usize;
                        if i < c.web_shortcuts.len() {
                            send(web, LB_DELETESTRING, i, 0);
                            c.web_shortcuts.remove(i);
                        }
                    }
                    1 => {
                        let word = send(key, HKM_GETHOTKEY, 0, 0) as u16;
                        if word != initial {
                            let Some(spec) = hotkey::from_hotkey_control_word(word) else {
                                warn("请设置有效热键");
                                continue;
                            };
                            c.general.hotkey = hotkey::format_hotkey(spec);
                        }
                        let number = |b| value(b).trim().parse::<usize>().ok();
                        let [Some(n), Some(d), Some(a), Some(b)] =
                            [max, depth, global, exclusive].map(number)
                        else {
                            warn("请输入有效整数");
                            continue;
                        };
                        if n == 0 || a == 0 || b == 0 {
                            warn("结果条数必须大于零");
                            continue;
                        }
                        c.general.max_results = n;
                        c.general.autostart = checked(auto);
                        c.general.trim_memory_on_hide = checked(trim);
                        c.general.theme = match send(mode, CB_GETCURSEL, 0, 0) {
                            1 => ThemeMode::Dark,
                            2 => ThemeMode::Light,
                            _ => ThemeMode::System,
                        };
                        c.portable.max_depth = d;
                        c.portable.use_everything_discovery = checked(discover);
                        c.portable.exclude_patterns = csv(value(exclude));
                        let ev = &mut c.everything;
                        ev.enabled = checked(enabled);
                        ev.global_mixed = checked(mixed);
                        ev.prefixes = csv(value(prefixes));
                        ev.global_max_results = a;
                        ev.prefix_max_results = b;
                        ev.instance = value(instance).trim().into();
                        if ev.instance.is_empty() {
                            ev.instance = "auto".into();
                        }
                        let p = &mut c.plugins;
                        for (field, b) in [
                            &mut p.apps_enabled,
                            &mut p.calculator_enabled,
                            &mut p.unit_converter_enabled,
                            &mut p.system_cmd_enabled,
                            &mut p.window_walker_enabled,
                            &mut p.shell_enabled,
                            &mut p.win_settings_enabled,
                            &mut p.web_search_enabled,
                        ]
                        .into_iter()
                        .zip(plugins.iter())
                        {
                            *field = checked(*b);
                        }
                        return Some(());
                    }
                    _ => {}
                }
            } else if !IsDialogMessageW(h, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
pub(super) unsafe fn font(size: i32) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        0,
        w!("Microsoft YaHei UI"),
    )
}
pub fn show_settings_dialog(
    owner_hwnd: isize,
    current: &AppConfig,
    _paths: &AppPaths,
    indexed_count: usize,
) -> Option<AppConfig> {
    unsafe {
        let mut controls = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as _,
            dwICC: ICC_TAB_CLASSES | ICC_HOTKEY_CLASS | ICC_STANDARD_CLASSES,
        };
        // GNU 测试宿主未嵌入 v6 清单时，基础控件已由 User32 注册。
        if !InitCommonControlsEx(&controls).as_bool() {
            controls.dwICC = ICC_TAB_CLASSES | ICC_HOTKEY_CLASS;
            InitCommonControlsEx(&controls).ok().ok()?;
        }
        let owner = HWND(owner_hwnd as _);
        let class = w!("RustRun.Settings");
        let module = GetModuleHandleW(None).ok()?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module,
            hCursor: LoadCursorW(None, IDC_ARROW).ok()?,
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszClassName: class,
            ..Default::default()
        });
        let title = HSTRING::from(format!("RustRun 设置 - {}", crate::version::VERSION));
        let h = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class,
            &title,
            WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            600,
            550,
            Some(owner),
            None,
            Some(module),
            None,
        )
        .ok()?;
        let scale = GetDpiForWindow(h) as f32 / 96.;
        let mut dialog = Dialog {
            h,
            font: font((15. * scale) as _),
            scale,
            groups: Default::default(),
        };
        let mut area = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut area)
            .ok()
            .ok()?;
        let r = area.rcWork;
        let width = (610. * scale) as i32;
        let height = (550. * scale) as i32;
        SetWindowPos(
            h,
            None,
            (r.left + r.right - width) / 2,
            (r.top + r.bottom - height) / 2,
            width,
            height,
            SWP_NOZORDER,
        )
        .ok()?;
        theme::apply_window_backdrop(
            h.0 as _,
            theme::resolve_palette(&current.general.theme).dark,
        );
        let mut c = current.clone();
        let restore = IsWindowEnabled(owner).as_bool();
        let _ = EnableWindow(owner, false);
        let result = dialog.build(&mut c, indexed_count);
        if restore {
            let _ = EnableWindow(owner, true);
        }
        drop(dialog);
        result.map(|_| c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 仅在有交互桌面时运行，自动关闭本线程的测试窗口。
    #[test]
    #[ignore]
    fn native_dialog_roundtrip() {
        unsafe {
            unsafe extern "system" fn save(_: HWND, _: u32, id: usize, _: u32) {
                let h = GetActiveWindow();
                if value(h).starts_with("RustRun 设置") {
                    let _ = KillTimer(None, id);
                    let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(1), LPARAM(0));
                }
            }
            let owner = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let cfg = AppConfig::default();
            assert_ne!(SetTimer(None, 0, 100, Some(save)), 0);
            let updated =
                show_settings_dialog(owner.0 as _, &cfg, &AppPaths::resolve(), 12).unwrap();
            assert!(IsWindowEnabled(owner).as_bool());
            DestroyWindow(owner).unwrap();
            assert_eq!(
                toml::to_string(&cfg).unwrap(),
                toml::to_string(&updated).unwrap()
            );
        }
    }
}
