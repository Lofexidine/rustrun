use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
pub const IDM_TRAY_OPEN: u32 = 40001;
pub const IDM_TRAY_SETTINGS: u32 = 40002;
pub const IDM_TRAY_REBUILD_INDEX: u32 = 40003;
pub const IDM_TRAY_OPEN_CONFIG: u32 = 40004;
pub const IDM_TRAY_AUTOSTART: u32 = 40005;
pub const IDM_TRAY_EXIT: u32 = 40006;

// 4×4 子采样，边缘按覆盖率写入预乘 BGRA。
unsafe fn lightning() -> windows::core::Result<HICON> {
    let mut pixels = [0u32; 1024];
    for (i, p) in pixels.iter_mut().enumerate() {
        let mut a = 0;
        let mut white = 0;
        for j in 0..16 {
            let x = (i % 32) as f32 + (j % 4) as f32 / 4. + 0.125;
            let y = (i / 32) as f32 + (j / 4) as f32 / 4. + 0.125;
            if ((x - 16.).abs() - 8.).max(0.).powi(2) + ((y - 16.).abs() - 8.).max(0.).powi(2)
                > 56.25
            {
                continue;
            }
            a += 1;
            if (y >= 4. && y < 17. && x >= 20. - (y - 4.) * 0.92 && x <= 20. - (y - 4.) * 0.32)
                || (y >= 14.
                    && y <= 28.
                    && x >= 16. - (y - 14.) * 0.32
                    && x <= 24. - (y - 14.) * 0.89)
            {
                white += 1;
            }
        }
        let channel = |v: u32| (v * (a - white) + 255 * white) / 16;
        *p = channel(255) << 24 | channel(30) << 16 | channel(117) << 8 | channel(244);
    }
    let color = CreateBitmap(32, 32, 1, 32, Some(pixels.as_ptr().cast()));
    let mask = CreateBitmap(32, 32, 1, 1, Some([0u8; 128].as_ptr().cast()));
    let result = if color.is_invalid() || mask.is_invalid() {
        Err(windows::core::Error::from_thread())
    } else {
        CreateIconIndirect(&ICONINFO {
            fIcon: TRUE,
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        })
    };
    let _ = DeleteObject(color.into());
    let _ = DeleteObject(mask.into());
    result
}

pub struct TrayIcon {
    data: NOTIFYICONDATAW,
}
impl TrayIcon {
    pub fn create(hwnd: isize, callback_msg: u32, hotkey: &str) -> Result<Self, String> {
        unsafe {
            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as _,
                hWnd: HWND(hwnd as _),
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: callback_msg,
                hIcon: lightning().map_err(|e| e.to_string())?,
                ..Default::default()
            };
            Self::fill_tip(&mut data, hotkey);
            let tray = Self { data };
            tray.restore()?;
            Ok(tray)
        }
    }
    fn fill_tip(data: &mut NOTIFYICONDATAW, hotkey: &str) {
        data.szTip.fill(0);
        let tip = format!("RustRun {hotkey} - {}", crate::version::VERSION);
        let capacity = data.szTip.len() - 1;
        for (slot, unit) in data.szTip.iter_mut().take(capacity).zip(tip.encode_utf16()) {
            *slot = unit;
        }
    }
    pub fn update_hotkey(&mut self, hotkey: &str) {
        Self::fill_tip(&mut self.data, hotkey);
        // Keep the new tip even if Explorer is restarting; restore() reuses it.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.data);
        }
    }
    pub(super) fn restore(&self) -> Result<(), String> {
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.data)
                .ok()
                .map_err(|e| e.to_string())
        }
    }
    pub fn show_context_menu(&self, autostart_checked: bool, hotkey: &str) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let open_label = format!("打开 RustRun {} ({hotkey})", crate::version::VERSION);
            for (id, title) in [
                (IDM_TRAY_OPEN, open_label.as_str()),
                (IDM_TRAY_SETTINGS, "设置..."),
                (0, ""),
                (IDM_TRAY_REBUILD_INDEX, "立即重建软件索引"),
                (IDM_TRAY_OPEN_CONFIG, "打开配置文件"),
                (IDM_TRAY_AUTOSTART, "开机自启"),
                (0, ""),
                (IDM_TRAY_EXIT, "退出"),
            ] {
                if id == 0 {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                } else {
                    let flags = if id == IDM_TRAY_AUTOSTART && autostart_checked {
                        MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    let _ = AppendMenuW(menu, flags, id as _, &HSTRING::from(title));
                }
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.data.hWnd);
            let _ = TrackPopupMenuEx(
                menu,
                (TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0,
                pt.x,
                pt.y,
                self.data.hWnd,
                None,
            );
            let _ = PostMessageW(Some(self.data.hWnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
    }
}
impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            let _ = DestroyIcon(self.data.hIcon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_tip_uses_updated_hotkey_and_clears_old_tail() {
        let mut data = NOTIFYICONDATAW::default();
        TrayIcon::fill_tip(&mut data, "Ctrl+Shift+F12");
        let first = String::from_utf16_lossy(&data.szTip);
        assert!(first.starts_with("RustRun Ctrl+Shift+F12 - "));
        TrayIcon::fill_tip(&mut data, "Win+R");
        let end = data.szTip.iter().position(|&unit| unit == 0).unwrap();
        let second = String::from_utf16_lossy(&data.szTip[..end]);
        assert_eq!(
            second,
            format!("RustRun Win+R - {}", crate::version::VERSION)
        );
        assert!(data.szTip[end..].iter().all(|&unit| unit == 0));
    }
}
