use crate::core::model::{IconKey, SearchResult};
use crate::platform::icon_cache::IconBitmapData;
use crate::platform::theme::ThemePalette;
use std::collections::HashMap;
use std::sync::Arc;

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

use crate::core::model::BuiltInIcon::*;
use windows::{
    core::{w, Interface, Result as WinResult, HRESULT},
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
};
pub const WIDTH: f32 = 680.;
pub const SEARCH: f32 = 58.;
pub const ROW: f32 = 54.;
pub const FOOT: f32 = 30.;
pub const PAD: f32 = 8.;
pub const RADIUS: f32 = 18.;
pub fn height(rows: usize) -> f32 {
    PAD * 2. + SEARCH + ROW * rows as f32 + FOOT
}
fn category(id: &str) -> &str {
    match id {
        "apps" => "应用",
        "window_walker" => "窗口",
        "calculator" => "计算器",
        "unit_converter" => "单位换算",
        "system_cmd" => "系统命令",
        "win_settings" => "系统设置",
        "everything" => "文件",
        "web_search" => "网页",
        "shell" => "终端",
        other => other,
    }
}
type Brush = ID2D1SolidColorBrush;
fn color([r, g, b, a]: [f32; 4]) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}
fn pt(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { x, y }
}
fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

// windows 0.58 将带矩阵的可选参数绑定到 Foundation_Numerics。
// ID2D1RenderTarget 的第 8 号槽为 CreateSolidColorBrush，默认属性允许传空。
unsafe fn brush(rt: &ID2D1RenderTarget, c: [f32; 4]) -> WinResult<Brush> {
    use std::ffi::c_void;
    type Create = unsafe extern "system" fn(
        *mut c_void,
        *const D2D1_COLOR_F,
        *const c_void,
        *mut *mut c_void,
    ) -> HRESULT;
    let table = *(rt.as_raw() as *const *const Create);
    let mut out = std::ptr::null_mut();
    (*table.add(8))(rt.as_raw(), &color(c), std::ptr::null(), &mut out).ok()?;
    Ok(Brush::from_raw(out))
}
struct Formats {
    title: IDWriteTextFormat,
    small: IDWriteTextFormat,
    badge: IDWriteTextFormat,
    symbol: IDWriteTextFormat,
}
impl Formats {
    unsafe fn new(write: &IDWriteFactory) -> WinResult<Self> {
        let format = |size| -> WinResult<IDWriteTextFormat> {
            let fmt = write.CreateTextFormat(
                w!("Microsoft YaHei UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let sign = write.CreateEllipsisTrimmingSign(&fmt)?;
            fmt.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &sign,
            )?;
            Ok(fmt)
        };
        let title = format(16.)?;
        let small = format(12.)?;
        let badge = format(12.)?;
        badge.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        let symbol = format(18.)?;
        symbol.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        Ok(Self {
            title,
            small,
            badge,
            symbol,
        })
    }
}
pub struct LauncherRenderer {
    formats: Option<Formats>,
    hwnd: HWND,
    factory: ID2D1Factory,
    write: IDWriteFactory,
    target: Option<ID2D1HwndRenderTarget>,
    icons: HashMap<IconKey, ID2D1Bitmap>,
}
impl LauncherRenderer {
    pub fn new(hwnd: isize) -> Result<Self, String> {
        unsafe {
            Ok(Self {
                hwnd: HWND(hwnd as _),
                factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| e.to_string())?,
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                    .map_err(|e| e.to_string())?,
                target: None,
                formats: None,
                icons: HashMap::new(),
            })
        }
    }
    pub fn resize(&mut self, width: u32, height: u32) {
        unsafe {
            if self
                .target
                .as_ref()
                .is_some_and(|rt| rt.Resize(&D2D_SIZE_U { width, height }).is_err())
            {
                self.release_transient_resources()
            }
        }
    }
    pub fn release_transient_resources(&mut self) {
        self.icons.clear();
        self.formats = None;
        self.target = None;
    }
    pub fn render(&mut self, f: &RenderFrame<'_>) -> Result<(), String> {
        unsafe { self.draw(f) }.map_err(|e| {
            self.release_transient_resources();
            e.to_string()
        })
    }
    unsafe fn draw(&mut self, f: &RenderFrame<'_>) -> WinResult<()> {
        if self.target.is_none() {
            self.target = Some(self.factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    ..Default::default()
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: self.hwnd,
                    pixelSize: D2D_SIZE_U {
                        width: f.width,
                        height: f.height,
                    },
                    ..Default::default()
                },
            )?);
        }
        let rt = self.target.as_ref().unwrap();
        rt.SetDpi(96. * f.dpi_scale, 96. * f.dpi_scale);
        let p = f.palette;
        let ink = brush(rt, p.text_primary)?;
        let muted = brush(rt, p.text_secondary)?;
        let highlight = brush(rt, p.text_highlight)?;
        let fill = brush(rt, p.accent)?;
        if self.formats.is_none() {
            self.formats = Some(Formats::new(&self.write)?);
        }
        let Formats {
            title,
            small,
            badge,
            symbol,
        } = self.formats.as_ref().unwrap();
        let white = brush(rt, [1.; 4])?;
        let box_at = |rect, r, c| {
            fill.SetColor(&color(c));
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: r,
                    radiusY: r,
                },
                &fill,
            );
        };
        let text = |s: &str,
                    fmt: &IDWriteTextFormat,
                    b: D2D_RECT_F,
                    pen: &Brush,
                    matches: Option<(&[usize], &Brush)>|
         -> WinResult<()> {
            if s.is_empty() {
                return Ok(());
            }
            let layout = self.write.CreateTextLayout(
                &s.encode_utf16().collect::<Vec<_>>(),
                fmt,
                b.right - b.left,
                b.bottom - b.top,
            )?;
            // 匹配器按字符计数，DirectWrite 按 UTF-16 码元计数。
            if let Some((indices, effect)) = matches {
                let mut offset = 0;
                for (i, ch) in s.chars().enumerate() {
                    let length = ch.len_utf16() as u32;
                    if indices.contains(&i) {
                        let range = DWRITE_TEXT_RANGE {
                            startPosition: offset,
                            length,
                        };
                        layout.SetDrawingEffect(effect, range)?;
                        layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range)?;
                    }
                    offset += length;
                }
            }
            rt.DrawTextLayout(pt(b.left, b.top), &layout, pen, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            Ok(())
        };
        let h = f.height as f32 / f.dpi_scale;
        rt.BeginDraw();
        let result = (|| -> WinResult<()> {
            let mut bg = p.window_bg;
            bg[3] = 1.;
            rt.Clear(Some(&color(bg)));
            let card = rect(0.5, 0.5, WIDTH - 0.5, h - 0.5);
            let escape = rect(WIDTH - 64., 21., WIDTH - 21., 45.);
            box_at(escape, 7., p.badge_bg);
            text("Esc", badge, escape, &muted, None)?;
            fill.SetColor(&color(p.border));
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: card,
                    radiusX: RADIUS,
                    radiusY: RADIUS,
                },
                &fill,
                1.,
                None,
            );
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(32., 33.),
                    radiusX: 8.,
                    radiusY: 8.,
                },
                &muted,
                2.,
                None,
            );
            rt.DrawLine(pt(38., 39.), pt(45., 46.), &muted, 2.5, None);
            let top = PAD + SEARCH;
            box_at(rect(16., top - 1., WIDTH - 16., top), 0., p.divider);
            for (i, res) in f.results.iter().enumerate() {
                let y = top + i as f32 * ROW;
                let selected = i == f.selected_index;
                if selected || Some(i) == f.hover_index {
                    box_at(
                        rect(PAD, y + 2., WIDTH - PAD, y + ROW - 2.),
                        10.,
                        if selected {
                            p.row_selected_bg
                        } else {
                            p.row_hover_bg
                        },
                    );
                }
                let foreground = if selected { &white } else { &ink };
                let secondary = if selected { &white } else { &muted };
                let icon = rect(24., y + 11., 56., y + 43.);
                if !self.icons.contains_key(&res.icon) && matches!(res.icon, IconKey::FilePath(_)) {
                    if let Some(d) = f
                        .icons
                        .get(&res.icon)
                        .filter(|d| d.width == 32 && d.height == 32 && d.bgra.len() == 4096)
                    {
                        let props = D2D1_BITMAP_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.,
                            dpiY: 96.,
                        };
                        if let Ok(b) = rt.CreateBitmap(
                            D2D_SIZE_U {
                                width: 32,
                                height: 32,
                            },
                            Some(d.bgra.as_ptr().cast()),
                            128,
                            &props,
                        ) {
                            if self.icons.len() >= 128 {
                                self.icons.clear();
                            }
                            self.icons.insert(res.icon.clone(), b);
                        }
                    }
                }
                if let Some(b) = self.icons.get(&res.icon) {
                    rt.DrawBitmap(
                        b,
                        Some(&icon),
                        1.,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                } else {
                    let glyph = match res.icon {
                        IconKey::BuiltIn(k) => match k {
                            Calculator => "±",
                            UnitConverter => "⇄",
                            SystemCmd => "⏻",
                            Window => "▣",
                            Shell => ">_",
                            Settings => "⚙",
                            Web => "◎",
                            Info => "i",
                            Folder => "▰",
                            File => "▤",
                            App => "▦",
                            PortableApp => "◇",
                        },
                        _ => "▤",
                    };
                    let mut tint = if selected { [1.; 4] } else { p.accent };
                    tint[3] = 0.16;
                    box_at(icon, 8., tint);
                    text(
                        glyph,
                        symbol,
                        icon,
                        if selected { &white } else { &highlight },
                        None,
                    )?;
                }
                let pending = f.confirm_pending_id == Some(res.id.as_str());
                let x = if pending { 525. } else { 587. };
                text(
                    &res.title,
                    title,
                    rect(70., y + 4., x - 8., y + 29.),
                    foreground,
                    Some((
                        &res.matched_indices,
                        if selected { &white } else { &highlight },
                    )),
                )?;
                text(
                    &res.subtitle,
                    small,
                    rect(70., y + 28., x - 8., y + 48.),
                    secondary,
                    None,
                )?;
                let tag = rect(x, y + 15., 658., y + 39.);
                if pending {
                    box_at(tag, 7., [0.75, 0.16, 0.10, 1.]);
                }
                text(
                    if pending {
                        "再次按 Enter 确认"
                    } else {
                        category(res.plugin_id)
                    },
                    badge,
                    tag,
                    if pending { &white } else { secondary },
                    None,
                )?;
            }
            let y = h - PAD - FOOT;
            if !f.results.is_empty() {
                box_at(rect(18., y + 2., WIDTH - 18., y + 3.), 0., p.divider);
            }
            let hint = if !f.status_hint.is_empty() {
                f.status_hint
            } else if f.results.is_empty() {
                "RustRun"
            } else {
                "↑ ↓  选择"
            };
            text(
                hint,
                small,
                rect(22., y + 4., 225., y + FOOT + 2.),
                &muted,
                None,
            )?;
            if !f.results.is_empty() {
                text(
                    "Ctrl + O  目录     Ctrl + C  复制     Ctrl + Shift + Enter  管理员",
                    small,
                    rect(231., y + 4., 566., y + FOOT + 2.),
                    &muted,
                    None,
                )?;
                let key = rect(575., y + 6., WIDTH - 20., y + 30.);
                box_at(key, 6., p.badge_bg);
                text("Enter  执行", badge, key, &ink, None)?;
            } else {
                text(
                    "应用 · 文件 · 窗口",
                    small,
                    rect(543., y + 4., WIDTH - 18., y + FOOT + 2.),
                    &muted,
                    None,
                )?;
            }
            Ok(())
        })();
        rt.EndDraw(None, None)?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::ThemeMode, core::model::ResultAction, platform::theme::resolve_palette};
    use windows::Win32::UI::WindowsAndMessaging::*;
    #[test]
    fn native_render_releases_and_recreates_target() {
        unsafe {
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                680,
                150,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut renderer = LauncherRenderer::new(h.0 as _).unwrap();
            let icon = IconKey::FilePath("test".into());
            let icons = HashMap::from([(
                icon.clone(),
                Arc::new(IconBitmapData {
                    width: 32,
                    height: 32,
                    bgra: vec![255; 4096],
                }),
            )]);
            let results = [SearchResult {
                id: "confirm".into(),
                plugin_id: "test",
                title: "🚀中文 RustRun".into(),
                matched_indices: vec![1, 2, 4],
                subtitle: "长路径".repeat(100),
                icon,
                score: 1,
                require_confirm: true,
                primary_action: ResultAction::Noop,
                secondary_actions: vec![],
            }];
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let frame = RenderFrame {
                    width: 680,
                    height: height(1) as _,
                    dpi_scale: 1.,
                    query: "中",
                    results: &results,
                    selected_index: 0,
                    hover_index: None,
                    confirm_pending_id: Some("confirm"),
                    status_hint: "测试",
                    palette: &resolve_palette(&mode),
                    icons: &icons,
                };
                renderer.render(&frame).unwrap();
                assert_eq!(renderer.icons.len(), 1);
                let fmt = renderer.formats.as_ref().unwrap().title.as_raw();
                renderer
                    .render(&RenderFrame {
                        confirm_pending_id: None,
                        selected_index: 1,
                        hover_index: Some(0),
                        ..frame
                    })
                    .unwrap();
                assert_eq!(renderer.formats.as_ref().unwrap().title.as_raw(), fmt);
                renderer.release_transient_resources();
                assert!(
                    renderer.icons.is_empty()
                        && renderer.target.is_none()
                        && renderer.formats.is_none()
                );
            }
            drop(renderer);
            DestroyWindow(h).unwrap();
        }
    }
}
