use super::{
    renderer::*,
    settings_window::{font, show_settings_dialog, value},
    tray::*,
    WorkerCommand as Cmd, WorkerEvent as Event,
};
use crate::{
    config::{AppConfig, AppPaths},
    core::{
        frecency::FrecencyStore,
        model::*,
        router::{EverythingQueryMode, QueryRouter},
    },
    everything::ipc::EverythingClient,
    indexer::AppCatalog,
    platform::{autostart, executor, hotkey, icon_cache::*, theme},
    plugins::everything::EverythingPlugin,
};
use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    core::{w, HSTRING},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{
            Controls::{EM_GETSEL, EM_SETCUEBANNER, EM_SETSEL},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};
const WM_APP_WORKER_EVENT: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02a3;
const TRAY: u32 = WM_APP + 2;
const KEY: u32 = WM_APP + 3;
const QUERY: u32 = WM_APP + 4;
const EDIT_ID: usize = 50;
const HOT: i32 = 41;
struct Workers {
    search: Sender<Cmd>,
    index: Sender<Cmd>,
    events: Receiver<Event>,
    generation: Arc<AtomicU64>,
    delay: Arc<AtomicU64>,
    threads: Vec<JoinHandle<()>>,
}
impl Workers {
    fn start(hwnd: isize, paths: AppPaths) -> Result<Self, String> {
        let (search, queries) = unbounded();
        let (index, jobs) = unbounded();
        let (tx, events) = unbounded();
        let generation = Arc::new(AtomicU64::new(0));
        let delay = Arc::new(AtomicU64::new(0));
        let mut pool = Self {
            search,
            index,
            events,
            generation: generation.clone(),
            delay: delay.clone(),
            threads: vec![],
        };
        let notify = move |event| {
            if tx.send(event).is_ok() {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd as _)),
                        WM_APP_WORKER_EVENT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        };
        let publish = notify.clone();
        pool.threads.push(
            thread::Builder::new()
                .name("SearchWorker".into())
                .spawn(move || {
                    let plugin = EverythingPlugin::new();
                    while let Ok(mut cmd) = queries.recv() {
                        // 新输入重启防抖计时，清空或隐藏时即使没有新任务也会使旧序号失效。
                        loop {
                            if matches!(cmd, Cmd::Shutdown) {
                                return;
                            }
                            match queries
                                .recv_timeout(Duration::from_millis(delay.load(Ordering::Relaxed)))
                            {
                                Ok(next) => cmd = next,
                                Err(RecvTimeoutError::Timeout) => break,
                                Err(_) => return,
                            }
                        }
                        if let Cmd::QueryEverything {
                            seq,
                            query,
                            max_results,
                            exclusive,
                            instance,
                        } = cmd
                        {
                            if seq != generation.load(Ordering::Acquire) {
                                continue;
                            }
                            let results = plugin.search_async(
                                &EverythingClient::new(&instance),
                                &query,
                                max_results,
                                exclusive,
                            );
                            if seq == generation.load(Ordering::Acquire) {
                                publish(Event::EverythingResults {
                                    seq,
                                    exclusive,
                                    results,
                                });
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?,
        );
        pool.threads.push(
            thread::Builder::new()
                .name("IndexIconWorker".into())
                .spawn(move || unsafe {
                    let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
                    let mut cache = IconCache::new(128);
                    while let Ok(cmd) = jobs.recv() {
                        match cmd {
                            Cmd::Shutdown => break,
                            Cmd::RebuildIndex { config } => notify(Event::IndexRebuilt {
                                catalog: AppCatalog::rebuild(&config, &paths),
                            }),
                            Cmd::RequestIcon {
                                key: key @ IconKey::FilePath(_),
                            } => {
                                let IconKey::FilePath(ref path) = key else {
                                    continue;
                                };
                                if let Some(bitmap) = cache.get(&key).or_else(|| {
                                    extract_icon_bgra(path, 32)
                                        .map(|d| cache.insert(key.clone(), d))
                                }) {
                                    notify(Event::IconReady { key, bitmap });
                                }
                            }
                            _ => {}
                        }
                    }
                    if com {
                        CoUninitialize();
                    }
                })
                .map_err(|e| e.to_string())?,
        );
        Ok(pool)
    }
}
impl Drop for Workers {
    fn drop(&mut self) {
        let _ = self.search.send(Cmd::Shutdown);
        let _ = self.index.send(Cmd::Shutdown);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
thread_local! {
 static STATE:RefCell<Option<App>>=const{RefCell::new(None)};
 static COLORS:Cell<(COLORREF,COLORREF)>=Cell::new((COLORREF(0),COLORREF(0)));
 static IME:Cell<bool>=const{Cell::new(false)};
}
fn rgb(c: [f32; 4]) -> COLORREF {
    COLORREF(
        (0..3)
            .map(|i| ((c[i] * 255.).round() as u32) << (8 * i))
            .sum(),
    )
}
unsafe fn post(h: HWND, msg: u32, key: usize) {
    let _ = PostMessageW(Some(h), msg, WPARAM(key), LPARAM(0));
}
unsafe extern "system" fn edit_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    parent: usize,
) -> LRESULT {
    match m {
        WM_IME_STARTCOMPOSITION => IME.set(true),
        WM_IME_ENDCOMPOSITION | WM_KILLFOCUS => IME.set(false),
        WM_KEYDOWN if !IME.get() => {
            let ctrl = GetKeyState(VK_CONTROL.0 as _) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as _) < 0;
            let vk = VIRTUAL_KEY(w.0 as _);
            let action = match vk {
                VK_UP => Some(10),
                VK_DOWN => Some(11),
                VK_TAB => Some(if shift { 10 } else { 11 }),
                VK_RETURN => Some(if ctrl && shift { 2 } else { 1 }),
                VK_ESCAPE => Some(12),
                VK_O if ctrl => Some(3),
                VK_C if ctrl => {
                    let mut start = 0u32;
                    let mut end = 0u32;
                    SendMessageW(
                        h,
                        EM_GETSEL,
                        Some(WPARAM(&mut start as *mut _ as _)),
                        Some(LPARAM(&mut end as *mut _ as _)),
                    );
                    if start == end {
                        Some(4)
                    } else {
                        None
                    }
                }
                VK_W if ctrl => Some(5),
                _ => None,
            };
            if let Some(a) = action {
                if vk != VK_RETURN || l.0 & (1 << 30) == 0 {
                    post(HWND(parent as _), KEY, a);
                }
                return LRESULT(0);
            }
        }
        WM_MOUSEWHEEL => {
            let _ = PostMessageW(Some(HWND(parent as _)), m, w, l);
            return LRESULT(0);
        }
        WM_CHAR if !IME.get() && matches!(w.0, 9 | 10 | 13 | 15 | 23 | 27) => return LRESULT(0),
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(h, Some(edit_proc), 1);
        }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}
struct App {
    h: HWND,
    edit: HWND,
    font: HFONT,
    scale: f32,
    work: RECT,
    visible: bool,
    geometry: Option<(i32, i32, i32, i32, f32)>,
    taskbar: u32,
    cfg: AppConfig,
    paths: AppPaths,
    palette: theme::ThemePalette,
    renderer: LauncherRenderer,
    tray: TrayIcon,
    workers: Workers,
    catalog: AppCatalog,
    router: QueryRouter,
    frecency: FrecencyStore,
    query: String,
    results: Vec<SearchResult>,
    selected: usize,
    hover: Option<usize>,
    pending: Option<String>,
    icons: HashMap<IconKey, Arc<IconBitmapData>>,
    requested: HashSet<IconKey>,
    hint: String,
}
fn register(h: HWND, s: &str) -> Result<(), String> {
    if let Some(spec) = hotkey::parse_hotkey(s) {
        return hotkey::register_global_hotkey(h.0 as _, HOT, spec);
    }
    if s.eq_ignore_ascii_case("Alt+Space") {
        return unsafe { RegisterHotKey(Some(h), HOT, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as _) }
            .map_err(|e| e.to_string());
    }
    Err(format!("无法识别热键 {s}"))
}
unsafe fn unregister(h: HWND) {
    hotkey::unregister_global_hotkey(h.0 as _, HOT);
    let _ = UnregisterHotKey(Some(h), HOT);
}
fn needs_confirmation(
    res: &SearchResult,
    key: usize,
    keyboard: bool,
    pending: Option<&str>,
) -> bool {
    res.require_confirm && key == 1 && (!keyboard || pending != Some(res.id.as_str()))
}
impl App {
    unsafe fn theme(&mut self) {
        self.palette = theme::resolve_palette(&self.cfg.general.theme);
        COLORS.set((rgb(self.palette.text_primary), rgb(self.palette.window_bg)));
        theme::apply_window_backdrop(self.h.0 as _, self.palette.dark);
        let _ = InvalidateRect(Some(self.edit), None, true);
        self.redraw();
    }
    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.h), None, false);
        }
    }
    fn px(&self, n: f32) -> i32 {
        (n * self.scale).round() as i32
    }
    unsafe fn layout(&mut self) {
        let r = self.work;
        let width = self.px(WIDTH);
        let ht = self.px(height(self.results.len()));
        let x = r.left + (r.right - r.left - width) / 2;
        let y = (r.top + (r.bottom - r.top) / 5)
            .min(r.bottom - ht)
            .max(r.top);
        let geometry = (x, y, width, ht, self.scale);
        if self.geometry == Some(geometry) {
            self.redraw();
            return;
        }
        let placed = SetWindowPos(self.h, Some(HWND_TOPMOST), x, y, width, ht, SWP_NOACTIVATE);
        let edit_placed = SetWindowPos(
            self.edit,
            None,
            self.px(58.),
            self.px(17.),
            self.px(538.),
            self.px(35.),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        self.renderer.resize(width as _, ht as _);
        let region = CreateRoundRectRgn(
            0,
            0,
            width + 1,
            ht + 1,
            self.px(RADIUS * 2.),
            self.px(RADIUS * 2.),
        );
        self.geometry = None;
        if SetWindowRgn(self.h, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        } else if placed.is_ok() && edit_placed.is_ok() {
            self.geometry = Some(geometry);
        }
        self.redraw();
    }
    unsafe fn show(&mut self) {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if !GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return;
        }
        self.work = info.rcWork;
        self.geometry = None;
        self.layout();
        self.scale = GetDpiForWindow(self.h) as f32 / 96.;
        let old = std::mem::replace(&mut self.font, font((24. * self.scale).round() as _));
        SendMessageW(
            self.edit,
            WM_SETFONT,
            Some(WPARAM(self.font.0 as _)),
            Some(LPARAM(1)),
        );
        if !old.is_invalid() {
            let _ = DeleteObject(old.into());
        }
        self.visible = true;
        self.theme();
        self.layout();
        let _ = ShowWindow(self.h, SW_SHOW);
        let _ = SetForegroundWindow(self.h);
        let _ = SetFocus(Some(self.edit));
    }
    unsafe fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        let _ = ShowWindow(self.h, SW_HIDE);
        self.workers.generation.fetch_add(1, Ordering::Release);
        self.query.clear();
        self.results.clear();
        self.icons.clear();
        self.requested.clear();
        self.pending = None;
        self.hover = None;
        self.selected = 0;
        self.hint.clear();
        let _ = SetWindowTextW(self.edit, w!(""));
        self.renderer.release_transient_resources();
        if self.cfg.general.trim_memory_on_hide {
            executor::trim_working_set();
        }
    }
    unsafe fn refresh(&mut self) {
        if !self.visible {
            return;
        }
        self.refresh_query(value(self.edit));
    }
    unsafe fn refresh_query(&mut self, query: String) {
        self.query = query;
        let seq = self.workers.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.selected = 0;
        self.pending = None;
        self.hint.clear();
        let mode = self.router.classify_everything(&self.query, &self.cfg);
        let exclusive = matches!(mode, EverythingQueryMode::Exclusive { .. });
        match mode {
            EverythingQueryMode::Exclusive { query, max_results }
            | EverythingQueryMode::GlobalMixed { query, max_results } => {
                self.workers
                    .delay
                    .store(self.cfg.everything.debounce_ms, Ordering::Relaxed);
                let _ = self.workers.search.send(Cmd::QueryEverything {
                    seq,
                    query,
                    max_results,
                    exclusive,
                    instance: self.cfg.everything.instance.clone(),
                });
            }
            _ => {}
        }
        self.results = if exclusive {
            Vec::new()
        } else {
            self.router
                .query_local(&self.query, &self.cfg, &self.catalog, &self.frecency)
        };
        self.update();
    }
    unsafe fn update(&mut self) {
        let rows =
            (((self.work.bottom - self.work.top) as f32 / self.scale - height(0)) / ROW) as usize;
        self.results.truncate(rows.max(1));
        self.hover = None;
        self.icons
            .retain(|k, _| self.results.iter().any(|r| &r.icon == k));
        self.requested
            .retain(|k| self.results.iter().any(|r| &r.icon == k));
        for r in &self.results {
            if matches!(r.icon, IconKey::FilePath(_)) && self.requested.insert(r.icon.clone()) {
                let _ = self.workers.index.send(Cmd::RequestIcon {
                    key: r.icon.clone(),
                });
            }
        }
        self.layout();
    }
    unsafe fn events(&mut self) {
        while let Ok(event) = self.workers.events.try_recv() {
            match event {
                Event::IndexRebuilt { catalog } => {
                    self.catalog = catalog;
                    self.refresh();
                    self.hint = format!("已索引 {} 项", self.catalog.len());
                    if self.visible {
                        self.redraw();
                    } else if self.cfg.general.trim_memory_on_hide {
                        self.renderer.release_transient_resources();
                        executor::trim_working_set();
                    }
                }
                Event::IconReady { key, bitmap }
                    if self.visible && self.requested.contains(&key) =>
                {
                    self.icons.insert(key, bitmap);
                    self.redraw();
                }
                Event::EverythingResults {
                    seq,
                    exclusive,
                    results,
                } if self.visible && seq == self.workers.generation.load(Ordering::Acquire) => {
                    let selected = self.results.get(self.selected).map(|r| r.id.clone());
                    self.results = self.router.merge_async_results(
                        std::mem::take(&mut self.results),
                        results,
                        if exclusive {
                            self.cfg.everything.prefix_max_results
                        } else {
                            self.cfg.general.max_results
                        },
                        exclusive,
                    );
                    self.update();
                    self.selected = self
                        .results
                        .iter()
                        .position(|r| Some(&r.id) == selected.as_ref())
                        .unwrap_or(0);
                    if self.pending != self.results.get(self.selected).map(|r| r.id.clone()) {
                        self.pending = None;
                    }
                }
                _ => {}
            }
        }
    }
    unsafe fn paint(&mut self) {
        let mut ps = PAINTSTRUCT::default();
        let _ = BeginPaint(self.h, &mut ps);
        if self.visible {
            let mut r = RECT::default();
            let _ = GetClientRect(self.h, &mut r);
            let frame = RenderFrame {
                width: r.right as _,
                height: r.bottom as _,
                dpi_scale: self.scale,
                query: &self.query,
                results: &self.results,
                selected_index: self.selected,
                hover_index: self.hover,
                confirm_pending_id: self.pending.as_deref(),
                status_hint: &self.hint,
                palette: &self.palette,
                icons: &self.icons,
            };
            if self.renderer.render(&frame).is_err() {
                if let Err(e) = self.renderer.render(&frame) {
                    eprintln!("绘制失败 {e}");
                }
            }
        }
        let _ = EndPaint(self.h, &ps);
    }

    unsafe fn action(&mut self, key: usize, keyboard: bool) {
        if !self.visible {
            return;
        }
        if key == 12 {
            self.hide();
            return;
        }
        let n = self.results.len();
        if n == 0 {
            return;
        }
        if key == 10 || key == 11 {
            self.selected = (self.selected + if key == 10 { n - 1 } else { 1 }) % n;
            self.pending = None;
            self.hover = None;
            self.redraw();
            return;
        }
        let res = &self.results[self.selected];
        let action = match key {
            1 => Some(res.primary_action.clone()),
            2 => res.admin_action(),
            3 => res.reveal_action(),
            4 => Some(ResultAction::CopyText {
                text: res.copy_text(),
            }),
            5 => match res.primary_action {
                ResultAction::ActivateWindow { hwnd } => Some(ResultAction::CloseWindow { hwnd }),
                _ => res
                    .secondary_actions
                    .iter()
                    .find(|s| matches!(s.action, ResultAction::CloseWindow { .. }))
                    .map(|s| s.action.clone()),
            },
            _ => None,
        };
        let Some(action) = action else { return };
        if needs_confirmation(res, key, keyboard, self.pending.as_deref()) {
            self.pending = Some(res.id.clone());
            self.redraw();
            return;
        }
        self.pending = None;
        if matches!(action, ResultAction::Noop) {
            return;
        }
        if let ResultAction::SetQueryText { text } = action {
            if SetWindowTextW(self.edit, &HSTRING::from(text)).is_ok() {
                self.frecency.record_use(&res.id);
                let len = GetWindowTextLengthW(self.edit);
                SendMessageW(
                    self.edit,
                    EM_SETSEL,
                    Some(WPARAM(len as _)),
                    Some(LPARAM(len as _)),
                );
            }
            return;
        }
        match executor::execute_action(&action) {
            Ok(()) => {
                self.frecency.record_use(&res.id);
                if matches!(action, ResultAction::CloseWindow { .. }) {
                    self.refresh();
                    let _ = SetTimer(Some(self.h), 1, 180, None);
                } else {
                    self.hide();
                }
            }
            Err(e) => {
                self.hint = e;
                self.redraw();
            }
        }
    }
    unsafe fn click(&mut self, row: usize, right: bool) {
        if self.selected != row {
            self.pending = None;
        }
        self.selected = row;
        self.redraw();
        if !right {
            self.action(1, false);
            return;
        }
        let Ok(menu) = CreatePopupMenu() else { return };
        let res = &self.results[row];
        for (id, s, enabled) in [
            (1, "执行", true),
            (2, "管理员运行", res.admin_action().is_some()),
            (3, "打开所在文件夹", res.reveal_action().is_some()),
            (4, "复制路径 / 结果", true),
        ] {
            let _ = AppendMenuW(
                menu,
                if enabled { MF_STRING } else { MF_GRAYED },
                id,
                &HSTRING::from(s),
            );
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let selected = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY).0,
            p.x,
            p.y,
            self.h,
            None,
        );
        let _ = DestroyMenu(menu);
        if selected.0 != 0 {
            self.action(selected.0 as _, false);
        }
        self.events();
    }
    fn rebuild(&self) {
        let _ = self.workers.index.send(Cmd::RebuildIndex {
            config: self.cfg.clone(),
        });
    }
    unsafe fn apply(&mut self, c: AppConfig) -> Result<(), String> {
        let change = c.general.hotkey != self.cfg.general.hotkey;
        let auto = c.general.autostart != self.cfg.general.autostart;
        if change {
            unregister(self.h);
            if let Err(e) = register(self.h, &c.general.hotkey) {
                let _ = register(self.h, &self.cfg.general.hotkey);
                return Err(e);
            }
        }
        let result = (|| {
            if auto {
                autostart::set_autostart(c.general.autostart)?;
            }
            c.save(&self.paths.config_file).map_err(|e| e.to_string())
        })();
        if let Err(e) = result {
            if change {
                unregister(self.h);
                let _ = register(self.h, &self.cfg.general.hotkey);
            }
            if auto {
                let _ = autostart::set_autostart(self.cfg.general.autostart);
            }
            return Err(e);
        }
        self.cfg = c;
        if change {
            self.tray.update_hotkey(&self.cfg.general.hotkey);
        }
        self.theme();
        self.refresh();
        Ok(())
    }
    unsafe fn command(&mut self, id: u32) -> Result<(), String> {
        match id {
            IDM_TRAY_OPEN => self.show(),
            IDM_TRAY_SETTINGS => {
                if let Some(c) =
                    show_settings_dialog(self.h.0 as _, &self.cfg, &self.paths, self.catalog.len())
                {
                    let reindex = c.portable != self.cfg.portable
                        || (c.portable.use_everything_discovery
                            && c.everything.instance != self.cfg.everything.instance);
                    self.apply(c)?;
                    if reindex {
                        self.rebuild();
                    }
                }
                if self.visible {
                    let _ = SetForegroundWindow(self.h);
                    let _ = SetFocus(Some(self.edit));
                }
            }
            IDM_TRAY_REBUILD_INDEX => self.rebuild(),
            IDM_TRAY_OPEN_CONFIG => executor::execute_action(&ResultAction::Launch {
                target: self.paths.config_file.to_string_lossy().into(),
                args: None,
                working_dir: None,
                as_admin: false,
            })?,
            IDM_TRAY_AUTOSTART => {
                let mut c = self.cfg.clone();
                c.general.autostart = !autostart::is_autostart_enabled();
                if c.general.autostart == self.cfg.general.autostart {
                    autostart::set_autostart(c.general.autostart)?;
                } else {
                    self.apply(c)?;
                }
            }
            IDM_TRAY_EXIT => PostQuitMessage(0),
            _ => {}
        }
        Ok(())
    }
    unsafe fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_PAINT => self.paint(),
            WM_HOTKEY if w.0 == HOT as usize => {
                if self.visible {
                    self.hide();
                } else {
                    self.show();
                }
            }
            WM_ACTIVATE if w.0 & 65535 == WA_INACTIVE as usize => self.hide(),
            WM_CLOSE => self.hide(),
            WM_TIMER if w.0 == 1 => {
                let _ = KillTimer(Some(self.h), 1);
                self.refresh();
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => self.theme(),
            WM_DPICHANGED if self.visible => self.show(),
            WM_APP_WORKER_EVENT => self.events(),
            QUERY if self.visible => {
                // 只合并编辑通知。索引、设置和窗口关闭仍能强制刷新相同输入。
                let query = value(self.edit);
                if query != self.query {
                    self.refresh_query(query);
                }
            }
            KEY => self.action(w.0, true),
            WM_MOUSEWHEEL => self.action(if (w.0 >> 16) as i16 > 0 { 10 } else { 11 }, false),
            WM_MOUSELEAVE => {
                self.hover = None;
                self.redraw();
            }
            WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP => {
                let x = l.0 as i16 as f32 / self.scale;
                let y = (l.0 >> 16) as i16 as f32 / self.scale - SEARCH - PAD;
                let row = (y / ROW) as usize;
                let hit = (x >= PAD && x < WIDTH - PAD && y >= 0. && row < self.results.len())
                    .then_some(row);
                if m == WM_MOUSEMOVE {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as _,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.h,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut track);
                    if hit != self.hover {
                        self.hover = hit;
                        self.redraw();
                    }
                } else if let Some(i) = hit {
                    self.click(i, m == WM_RBUTTONUP);
                } else {
                    let _ = SetFocus(Some(self.edit));
                }
            }
            TRAY => match l.0 as u32 {
                WM_LBUTTONUP => self.show(),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    self.tray.show_context_menu(
                        autostart::is_autostart_enabled(),
                        &self.cfg.general.hotkey,
                    );
                    self.events();
                }
                _ => {}
            },
            WM_COMMAND => {
                if let Err(e) = self.command(w.0 as u32) {
                    MessageBoxW(
                        Some(self.h),
                        &HSTRING::from(e),
                        w!("RustRun"),
                        MB_ICONWARNING,
                    );
                }
                self.events();
                self.redraw();
            }
            _ if m == self.taskbar => {
                let _ = self.tray.restore();
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

// 模态菜单、设置窗口和系统 API 都可能重入窗口过程。
// 同步颜色查询独立处理，其他状态仅在外层借用，避免可变别名。
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_CTLCOLOREDIT {
        let dc = HDC(w.0 as _);
        let (fg, bg) = COLORS.get();
        SetTextColor(dc, fg);
        SetBkColor(dc, bg);
        SetDCBrushColor(dc, bg);
        return LRESULT(GetStockObject(DC_BRUSH).0 as _);
    }
    if m == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if m == WM_COMMAND && w.0 & 65535 == EDIT_ID {
        if (w.0 >> 16) == EN_CHANGE as usize {
            post(h, QUERY, 0);
        }
        return LRESULT(0);
    }
    let result = STATE.with(|state| {
        let Ok(mut slot) = state.try_borrow_mut() else {
            if m == WM_COMMAND
                && l.0 == 0
                && (IDM_TRAY_OPEN..=IDM_TRAY_EXIT).contains(&(w.0 as u32))
            {
                post(h, WM_COMMAND, w.0);
            }
            return None;
        };
        slot.as_mut()?.message(m, w, l)
    });
    result.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}
unsafe fn init(h: HWND, cfg: AppConfig, paths: AppPaths) -> Result<App, String> {
    let edit = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("EDIT"),
        w!(""),
        WS_VISIBLE | WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as _),
        0,
        0,
        1,
        1,
        Some(h),
        Some(HMENU(EDIT_ID as _)),
        None,
        None,
    )
    .map_err(|e| e.to_string())?;
    SendMessageW(
        edit,
        EM_SETCUEBANNER,
        Some(WPARAM(1)),
        Some(LPARAM(w!("搜索应用、文件和窗口").as_ptr() as _)),
    );
    SetWindowSubclass(edit, Some(edit_proc), 1, h.0 as _)
        .ok()
        .map_err(|e| e.to_string())?;
    let app = App {
        h,
        edit,
        font: HFONT::default(),
        scale: 1.,
        work: RECT::default(),
        visible: false,
        geometry: None,
        taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
        palette: theme::resolve_palette(&cfg.general.theme),
        renderer: LauncherRenderer::new(h.0 as _)?,
        tray: TrayIcon::create(h.0 as _, TRAY, &cfg.general.hotkey)?,
        catalog: AppCatalog::load_cache(&paths),
        router: QueryRouter::new(),
        frecency: FrecencyStore::load(&paths.frecency_file),
        workers: Workers::start(h.0 as _, paths.clone())?,
        cfg,
        paths,
        query: String::new(),
        results: vec![],
        selected: 0,
        hover: None,
        pending: None,
        icons: HashMap::new(),
        requested: HashSet::new(),
        hint: String::new(),
    };
    Ok(app)
}
unsafe fn create_window() -> Result<HWND, String> {
    let class = w!("RustRun.Launcher");
    let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class,
        hCursor: LoadCursorW(None, IDC_ARROW).map_err(|e| e.to_string())?,
        ..Default::default()
    });
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        class,
        w!("RustRun"),
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        680,
        96,
        None,
        None,
        Some(instance),
        None,
    )
    .map_err(|e| e.to_string())?;
    Ok(h)
}
pub fn run_app(config: AppConfig, paths: AppPaths) -> Result<(), String> {
    unsafe {
        let h = create_window()?;
        let mut app = match init(h, config, paths) {
            Ok(a) => a,
            Err(e) => {
                let _ = DestroyWindow(h);
                return Err(e);
            }
        };
        app.theme();
        app.rebuild();
        if let Err(e) = register(h, &app.cfg.general.hotkey) {
            MessageBoxW(
                Some(h),
                &HSTRING::from(format!("热键注册失败，可使用托盘打开。\n{e}")),
                w!("RustRun"),
                MB_ICONWARNING,
            );
        }
        STATE.with(|s| s.replace(Some(app)));
        let mut msg = MSG::default();
        let result = loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                0 => break Ok(()),
                -1 => break Err(windows::core::Error::from_thread().to_string()),
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        };
        unregister(h);
        let app = STATE.with(|s| s.take()).unwrap();
        let font = app.font;
        drop(app);
        let _ = DestroyWindow(h);
        if !font.is_invalid() {
            let _ = DeleteObject(font.into());
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dummy() -> SearchResult {
        SearchResult {
            id: "test".into(),
            plugin_id: "test",
            title: "测试".into(),
            subtitle: "".into(),
            icon: IconKey::BuiltIn(BuiltInIcon::SystemCmd),
            score: 1,
            matched_indices: vec![],
            require_confirm: true,
            primary_action: ResultAction::Noop,
            secondary_actions: vec![],
        }
    }
    #[test]
    fn only_enter_can_confirm_same_result() {
        let res = dummy();
        assert!(needs_confirmation(&res, 1, true, None));
        assert!(needs_confirmation(&res, 1, true, Some("other")));
        assert!(needs_confirmation(&res, 1, false, Some("test")));
        assert!(!needs_confirmation(&res, 1, true, Some("test")));
    }
    #[test]
    #[ignore]
    fn native_popup_lifecycle() {
        unsafe {
            let h = create_window().unwrap();
            let mut app = init(h, AppConfig::default(), AppPaths::resolve()).unwrap();
            assert_eq!(app.workers.threads.len(), 2);
            app.show();
            SetWindowTextW(app.edit, w!("中文输入")).unwrap();
            app.refresh();
            assert_eq!(app.query, "中文输入");
            let seq = app.workers.generation.load(Ordering::Acquire);
            app.message(QUERY, WPARAM(0), LPARAM(0));
            assert_eq!(seq, app.workers.generation.load(Ordering::Acquire));
            app.refresh();
            assert_eq!(seq + 1, app.workers.generation.load(Ordering::Acquire));
            app.results = vec![dummy()];
            app.update();
            app.paint();
            app.action(1, true);
            assert_eq!(app.pending.as_deref(), Some("test"));
            app.action(1, true);
            assert!(app.pending.is_none());
            app.hide();
            assert!(!IsWindowVisible(h).as_bool() && value(app.edit).is_empty());
            let f = app.font;
            drop(app);
            DestroyWindow(h).unwrap();
            let _ = DeleteObject(f.into());
        }
    }
}
