use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

/// 全局热键的修饰键组合和虚拟键码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeySpec {
    pub modifiers: u32,
    pub vk: u32,
}

const KEYS: &[(u32, &str)] = &[
    (8, "Backspace"),
    (9, "Tab"),
    (13, "Enter"),
    (27, "Esc"),
    (32, "Space"),
    (33, "PageUp"),
    (34, "PageDown"),
    (35, "End"),
    (36, "Home"),
    (45, "Insert"),
    (46, "Delete"),
    (112, "F1"),
    (113, "F2"),
    (114, "F3"),
    (115, "F4"),
    (116, "F5"),
    (117, "F6"),
    (118, "F7"),
    (119, "F8"),
    (120, "F9"),
    (121, "F10"),
    (122, "F11"),
    (123, "F12"),
];

// 注册标志、配置名称、控件高字节标志。
const MODS: &[(u32, &str, u8)] = &[
    (MOD_CONTROL.0, "Ctrl", 2),
    (MOD_ALT.0, "Alt", 4),
    (MOD_SHIFT.0, "Shift", 1),
    (MOD_WIN.0, "Win", 0),
];

pub fn parse_hotkey(spec: &str) -> Option<HotkeySpec> {
    let mut parts = spec.split('+').map(str::trim);
    let key = parts.next_back()?.to_ascii_uppercase();
    let vk = match key.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => u32::from(*c),
        _ => {
            KEYS.iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(&key))?
                .0
        }
    };
    let mut modifiers = 0;
    for part in parts {
        let bit = match part.to_ascii_lowercase().as_str() {
            "control" => MOD_CONTROL.0,
            "super" => MOD_WIN.0,
            _ => {
                MODS.iter()
                    .find(|(_, name, _)| name.eq_ignore_ascii_case(part))?
                    .0
            }
        };
        if modifiers & bit != 0 {
            return None;
        }
        modifiers |= bit;
    }
    Some(HotkeySpec { modifiers, vk })
}

pub fn format_hotkey(spec: HotkeySpec) -> String {
    let mut text = String::new();
    for &(bit, name, _) in MODS {
        if spec.modifiers & bit != 0 {
            text.push_str(name);
            text.push('+');
        }
    }
    match spec.vk {
        48..=57 | 65..=90 => text.push(spec.vk as u8 as char),
        vk => match KEYS.iter().find(|pair| pair.0 == vk) {
            Some((_, name)) => text.push_str(name),
            None => return String::new(),
        },
    }
    text
}

pub fn from_hotkey_control_word(word: u16) -> Option<HotkeySpec> {
    let [vk, flags] = word.to_le_bytes();
    if vk == 0 || flags & !0xf != 0 {
        return None;
    }
    let mut modifiers = 0;
    for &(bit, _, flag) in MODS {
        if flags & flag != 0 {
            modifiers |= bit;
        }
    }
    Some(HotkeySpec {
        modifiers,
        vk: vk.into(),
    })
}

pub fn to_hotkey_control_word(spec: HotkeySpec) -> u16 {
    // EXT 表示扩展键。控件不能表达 Win，返回空值以免静默丢失修饰键。
    if !(1..=255).contains(&spec.vk) || spec.modifiers & !7 != 0 {
        return 0;
    }
    let mut flags = if matches!(spec.vk, 33..=40 | 45 | 46) {
        8
    } else {
        0
    };
    for &(bit, _, flag) in MODS {
        if spec.modifiers & bit != 0 {
            flags |= flag;
        }
    }
    u16::from_le_bytes([spec.vk as u8, flags])
}

pub fn register_global_hotkey(hwnd: isize, id: i32, spec: HotkeySpec) -> Result<(), String> {
    unsafe {
        RegisterHotKey(
            Some(HWND(hwnd as _)),
            id,
            HOT_KEY_MODIFIERS(spec.modifiers) | MOD_NOREPEAT,
            spec.vk,
        )
    }
    .map_err(|e| {
        format!(
            "注册热键 {} 失败，可能与其他程序冲突或被系统保留，请更换组合键。{e}",
            format_hotkey(spec)
        )
    })
}

pub fn unregister_global_hotkey(hwnd: isize, id: i32) {
    unsafe {
        let _ = UnregisterHotKey(Some(HWND(hwnd as _)), id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for (name, word) in [
            ("Alt+Space", 0x0420),
            ("Ctrl+Shift+P", 0x0350),
            ("Alt+F1", 0x0470),
            ("Ctrl+Delete", 0x0a2e),
            ("Shift+9", 0x0139),
        ] {
            let spec = parse_hotkey(name).unwrap();
            assert_eq!(format_hotkey(spec), name);
            assert_eq!(to_hotkey_control_word(spec), word);
            assert_eq!(from_hotkey_control_word(word), Some(spec));
        }
        for &(vk, name) in KEYS {
            for modifiers in 0..16 {
                let spec = HotkeySpec { vk, modifiers };
                assert_eq!(parse_hotkey(&format_hotkey(spec)), Some(spec), "{name}");
                if modifiers < 8 {
                    assert_eq!(
                        from_hotkey_control_word(to_hotkey_control_word(spec)),
                        Some(spec)
                    );
                }
            }
        }
    }

    #[test]
    fn aliases_and_invalid_input() {
        assert_eq!(
            parse_hotkey(" control + shift + p "),
            parse_hotkey("Ctrl+Shift+P")
        );
        let win = parse_hotkey("Super+r").unwrap();
        assert_eq!(format_hotkey(win), "Win+R");
        assert_eq!(to_hotkey_control_word(win), 0);
        assert_eq!(from_hotkey_control_word(0x0824), parse_hotkey("Home"));
        assert_eq!(from_hotkey_control_word(0x0200), None);
        for bad in ["", "Alt+", "Ctrl++P", "Ctrl+Control+P", "A+B", "F13"] {
            assert_eq!(parse_hotkey(bad), None);
        }
    }
}
