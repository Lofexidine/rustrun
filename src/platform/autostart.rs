use windows::{
    core::{w, PCWSTR},
    Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*},
};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("RustRun");

/// 仅将非空的字符串启动项视为启用。
pub fn is_autostart_enabled() -> bool {
    let mut bytes = 0;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        )
        .is_ok()
            && bytes > 2
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if !enabled {
        let mut key = HKEY::default();
        unsafe {
            let status = RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_SET_VALUE, &mut key);
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            status.ok().map_err(|e| format!("打开自启项失败：{e}"))?;
            let result = RegDeleteValueW(key, NAME);
            let _ = RegCloseKey(key);
            if result == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            return result.ok().map_err(|e| format!("删除自启项失败：{e}"));
        }
    }

    // REG_SZ 的字节长度包含 UTF-16 终止符。
    let exe = std::env::current_exe().map_err(|e| format!("读取程序路径失败：{e}"))?;
    let bytes: Vec<u8> = format!("\"{}\"\0", exe.display())
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ.0,
            Some(bytes.as_ptr().cast()),
            bytes.len() as u32,
        )
        .ok()
        .map_err(|e| format!("写入自启项失败：{e}"))
    }
}
