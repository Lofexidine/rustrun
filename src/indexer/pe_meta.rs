use std::path::Path;

/// 从 Windows PE 可执行文件中提取的版本元数据
#[derive(Debug, Clone, Default)]
pub struct PeMetadata {
    pub product_name: Option<String>,
    pub file_description: Option<String>,
}

/// 读取 `.exe` 的 ProductName 与 FileDescription（优先简体中文，回退英文与声明语言页）
#[cfg(windows)]
pub fn read_pe_metadata(path: &Path) -> PeMetadata {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    let wide_path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), Some(&mut handle));
        if size == 0 || size > 2 * 1024 * 1024 {
            return PeMetadata::default();
        }

        let mut buffer = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            PCWSTR(wide_path.as_ptr()),
            None,
            size,
            buffer.as_mut_ptr() as *mut c_void,
        )
        .is_err()
        {
            return PeMetadata::default();
        }

        // 收集候选语言代码页：先查 PE 自身声明的 Translation 表，再补常见中文/英文页
        let mut lang_codes: Vec<(u16, u16)> = Vec::new();
        let trans_query: Vec<u16> = "\\VarFileInfo\\Translation\0".encode_utf16().collect();
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if VerQueryValueW(
            buffer.as_ptr() as *const c_void,
            PCWSTR(trans_query.as_ptr()),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            && !ptr.is_null()
            && len >= 4
        {
            let count = (len as usize) / 4;
            let pairs = std::slice::from_raw_parts(ptr as *const u16, count * 2);
            for chunk in pairs.chunks_exact(2) {
                lang_codes.push((chunk[0], chunk[1]));
            }
        }

        // 优先尝试简体中文 (0804) 与通用英语 (0409)
        let mut ordered = Vec::new();
        for &(lang, cp) in &lang_codes {
            if lang == 0x0804 {
                ordered.push((lang, cp));
            }
        }
        ordered.push((0x0804, 0x04B0));
        for &(lang, cp) in &lang_codes {
            if !ordered.contains(&(lang, cp)) {
                ordered.push((lang, cp));
            }
        }
        for fallback in [(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)] {
            if !ordered.contains(&fallback) {
                ordered.push(fallback);
            }
        }

        let mut meta = PeMetadata::default();
        for &(lang, cp) in &ordered {
            if meta.product_name.is_none() {
                meta.product_name = query_string(&buffer, lang, cp, "ProductName");
            }
            if meta.file_description.is_none() {
                meta.file_description = query_string(&buffer, lang, cp, "FileDescription");
            }
            if meta.product_name.is_some() && meta.file_description.is_some() {
                break;
            }
        }
        meta
    }
}

#[cfg(windows)]
unsafe fn query_string(buffer: &[u8], lang: u16, cp: u16, key: &str) -> Option<String> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::VerQueryValueW;

    let sub_block = format!("\\StringFileInfo\\{:04x}{:04x}\\{}\0", lang, cp, key);
    let wide_key: Vec<u16> = sub_block.encode_utf16().collect();
    let mut ptr: *mut c_void = std::ptr::null_mut();
    let mut len = 0u32;

    if VerQueryValueW(
        buffer.as_ptr() as *const c_void,
        PCWSTR(wide_key.as_ptr()),
        &mut ptr,
        &mut len,
    )
    .as_bool()
        && !ptr.is_null()
        && len > 1
    {
        let slice = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let actual_len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let text = String::from_utf16_lossy(&slice[..actual_len])
            .trim()
            .to_string();
        if !text.is_empty() && text.len() <= 120 {
            return Some(text);
        }
    }
    None
}

#[cfg(not(windows))]
pub fn read_pe_metadata(_path: &Path) -> PeMetadata {
    PeMetadata::default()
}
