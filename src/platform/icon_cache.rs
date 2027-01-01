use crate::core::model::IconKey;
use lru::LruCache;
use std::num::NonZeroUsize;
use std::sync::Arc;

/// 预乘 Alpha 的 BGRA32 位图数据（直接适配 Direct2D `DXGI_FORMAT_B8G8R8A8_UNORM`）
#[derive(Debug, Clone)]
pub struct IconBitmapData {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// 有界 LRU 图标缓存，严格限制图标内存占用
pub struct IconCache {
    cache: LruCache<IconKey, Arc<IconBitmapData>>,
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        let cap = NonZeroUsize::new(capacity.max(16)).unwrap();
        Self {
            cache: LruCache::new(cap),
        }
    }

    pub fn get(&mut self, key: &IconKey) -> Option<Arc<IconBitmapData>> {
        self.cache.get(key).cloned()
    }

    pub fn insert(&mut self, key: IconKey, data: IconBitmapData) -> Arc<IconBitmapData> {
        let arc = Arc::new(data);
        self.cache.put(key, arc.clone());
        arc
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }
}

use windows::{
    core::PCWSTR,
    Win32::{
        Graphics::Gdi::*,
        Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

/// 用空句柄表示尚未取得的资源，使中途失败也走同一清理路径。
struct IconSurface {
    icon: HICON,
    screen: HDC,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}

impl Drop for IconSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_invalid() {
                SelectObject(self.dc, self.previous);
            }
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
            if !self.screen.is_invalid() {
                ReleaseDC(None, self.screen);
            }
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// 提取指定尺寸的自顶向下预乘 BGRA 图标。
pub fn extract_icon_bgra(path: &str, size: u32) -> Option<IconBitmapData> {
    if path.is_empty() || path.contains('\0') || size == 0 {
        return None;
    }
    let side = i32::try_from(size).ok()?;
    let len = size.checked_mul(size)?.checked_mul(4)? as usize;
    if len > isize::MAX as usize {
        return None;
    }

    let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
    if (path.starts_with('.') && !path.contains(['/', '\\']))
        || !std::path::Path::new(path).exists()
    {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
    let mut info = SHFILEINFOW::default();
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: side,
        biHeight: -side,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    unsafe {
        if SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        ) == 0
        {
            return None;
        }
        let mut s = IconSurface {
            icon: info.hIcon,
            screen: GetDC(None),
            dc: HDC::default(),
            bitmap: HBITMAP::default(),
            previous: HGDIOBJ::default(),
        };
        if s.screen.is_invalid() {
            return None;
        }
        s.dc = CreateCompatibleDC(Some(s.screen));
        if s.dc.is_invalid() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        s.bitmap = CreateDIBSection(Some(s.dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            return None;
        }
        s.previous = SelectObject(s.dc, s.bitmap.into());
        if s.previous.is_invalid() {
            return None;
        }

        let bits = bits.cast::<u8>();
        bits.write_bytes(0, len);
        DrawIconEx(s.dc, 0, 0, s.icon, side, side, 0, None, DI_NORMAL).ok()?;
        GdiFlush().ok().ok()?;
        // 透明黑底上的 AlphaBlend 输出已经预乘，重复乘 Alpha 会造成暗边。
        let mut bgra = std::slice::from_raw_parts(bits, len).to_vec();
        if bgra.chunks_exact(4).all(|p| p[3] == 0) {
            DrawIconEx(s.dc, 0, 0, s.icon, side, side, 0, None, DI_MASK).ok()?;
            GdiFlush().ok().ok()?;
            let mask = std::slice::from_raw_parts(bits, len);
            // 黑色 AND 掩码可识别纯黑的不透明像素，透明像素已为全零。
            for (p, m) in bgra.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                if m[0] == 0 || p[..3] != [0; 3] {
                    p[3] = 255;
                }
            }
        }
        Some(IconBitmapData {
            width: size,
            height: size,
            bgra,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_icon_is_premultiplied() {
        assert!(extract_icon_bgra(".txt", 0).is_none());
        let icon = extract_icon_bgra(".txt", 32).unwrap();
        assert_eq!(icon.bgra.len(), 32 * 32 * 4);
        assert!(icon.bgra.chunks_exact(4).any(|p| p[3] != 0));
        assert!(icon
            .bgra
            .chunks_exact(4)
            .all(|p| p[..3].iter().all(|&c| c <= p[3])));
    }
}
