use crate::indexer::app_entry::{AppEntry, AppSource};
use crate::indexer::pe_meta::read_pe_metadata;
use crate::indexer::portable::is_noisy_executable;
use std::fs;
use std::path::{Path, PathBuf};

/// 扫描所有 Windows 常规应用入口：
/// 开始菜单、桌面快捷方式、UWP/MSIX 应用、注册表 App Paths、Scoop 与 Winget 便携链接
pub fn scan_standard_sources() -> Vec<AppEntry> {
    let mut entries = Vec::new();

    // 1. 开始菜单（用户 + 公共）
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let user_sm = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs");
        scan_shortcuts_dir(&user_sm, AppSource::StartMenu, 360, &mut entries);
    }
    if let Some(progdata) = std::env::var_os("PROGRAMDATA") {
        let common_sm = PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs");
        scan_shortcuts_dir(&common_sm, AppSource::StartMenu, 350, &mut entries);
    }

    // 2. 桌面快捷方式（用户 + 公共桌面）
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let desktop = PathBuf::from(&profile).join("Desktop");
        scan_shortcuts_dir(&desktop, AppSource::Desktop, 310, &mut entries);

        // 3. Scoop shims（绿色命令行与 GUI 工具）
        let scoop_shims = PathBuf::from(&profile).join(r"scoop\shims");
        scan_shims_dir(&scoop_shims, &mut entries);
    }
    if let Some(public) = std::env::var_os("PUBLIC") {
        let pub_desktop = PathBuf::from(public).join("Desktop");
        scan_shortcuts_dir(&pub_desktop, AppSource::Desktop, 300, &mut entries);
    }

    // 4. Winget portable links
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let winget_links = PathBuf::from(local).join(r"Microsoft\WinGet\Links");
        scan_shims_dir(&winget_links, &mut entries);
    }

    // 5. 注册表 App Paths
    #[cfg(windows)]
    entries.extend(scan_registry_app_paths());

    // 6. 非系统 PATH 目录顶层可执行程序（例如 PowerShell 7 的 pwsh.exe 等）
    scan_user_path_dirs(&mut entries);

    // 7. UWP / MSIX 应用（shell:AppsFolder）
    #[cfg(windows)]
    entries.extend(scan_uwp_apps());

    entries
}

/// 扫描 PATH 环境变量中非 Windows 系统目录的顶层 `.exe`（如 `pwsh.exe`）
fn scan_user_path_dirs(out: &mut Vec<AppEntry>) {
    let Some(path_var) = std::env::var_os("PATH") else {
        return;
    };
    let empty_excludes: Vec<String> = Vec::new();
    let mut seen_dirs = std::collections::HashSet::new();

    for dir in std::env::split_paths(&path_var) {
        if !dir.is_dir() {
            continue;
        }
        let lower = dir.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
        if !seen_dirs.insert(lower.clone()) {
            continue;
        }
        // 跳过 Windows 系统核心目录与常见开发依赖目录，避免海量底层命令淹没搜索结果
        if lower.starts_with(r"c:\windows")
            || lower.contains(r"\windows\system32")
            || lower.contains(r"\windows\syswow64")
            || lower.contains(r"\node_modules\")
            || lower.contains(r"\.git\")
        {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                continue;
            }
            if is_noisy_executable(&path, &empty_excludes) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let pe = read_pe_metadata(&path);
            let mut aliases = vec![stem.to_string()];
            if let Some(prod) = &pe.product_name {
                if !prod.eq_ignore_ascii_case(stem) {
                    aliases.push(prod.clone());
                }
            }
            if let Some(desc) = &pe.file_description {
                if !desc.eq_ignore_ascii_case(stem)
                    && !aliases.iter().any(|a| a.eq_ignore_ascii_case(desc))
                {
                    aliases.push(desc.clone());
                }
            }
            out.push(AppEntry {
                name: stem.to_string(),
                target_path: path.to_string_lossy().to_string(),
                lnk_path: None,
                args: None,
                working_dir: path.parent().map(|d| d.to_string_lossy().to_string()),
                uwp_aumid: None,
                description: pe
                    .file_description
                    .or(pe.product_name)
                    .unwrap_or_else(|| AppSource::AppPaths.label().to_string()),
                aliases,
                source: AppSource::AppPaths,
                base_priority: 280,
            });
        }
    }
}

fn scan_shortcuts_dir(dir: &Path, source: AppSource, base_priority: i32, out: &mut Vec<AppEntry>) {
    if !dir.is_dir() {
        return;
    }
    walk_shortcuts(dir, 0, 5, source, base_priority, out);
}

fn walk_shortcuts(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    source: AppSource,
    base_priority: i32,
    out: &mut Vec<AppEntry>,
) {
    if depth > max_depth {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };

    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_shortcuts(&path, depth + 1, max_depth, source, base_priority, out);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("lnk") {
            continue;
        }

        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let stem_lower = stem.to_ascii_lowercase();
        if stem_lower.contains("uninstall")
            || stem_lower.contains("卸载")
            || stem_lower.contains("readme")
            || stem_lower.contains("help")
            || stem_lower.contains("官网")
        {
            continue;
        }

        #[cfg(windows)]
        if let Some(resolved) = resolve_lnk(&path) {
            let target_path = if resolved.target.is_empty() {
                path.to_string_lossy().to_string()
            } else {
                resolved.target
            };
            let target_lower = target_path.to_ascii_lowercase();
            if target_lower.ends_with(".chm")
                || target_lower.ends_with(".hlp")
                || target_lower.ends_with(".txt")
                || target_lower.ends_with(".url")
                || target_lower.contains("unins")
            {
                continue;
            }

            let mut aliases = Vec::new();
            if let Some(exe_stem) = Path::new(&target_path)
                .file_stem()
                .and_then(|s| s.to_str())
            {
                if !exe_stem.eq_ignore_ascii_case(stem) {
                    aliases.push(exe_stem.to_string());
                }
            }
            if !resolved.description.is_empty()
                && !resolved.description.eq_ignore_ascii_case(stem)
            {
                aliases.push(resolved.description.clone());
            }

            // 补充目标 exe 的 PE 产品名，便于中英文互搜
            let pe = read_pe_metadata(Path::new(&target_path));
            if let Some(prod) = pe.product_name {
                if !prod.eq_ignore_ascii_case(stem)
                    && !aliases.iter().any(|a| a.eq_ignore_ascii_case(&prod))
                {
                    aliases.push(prod);
                }
            }

            out.push(AppEntry {
                name: stem.to_string(),
                target_path,
                lnk_path: Some(path.to_string_lossy().to_string()),
                args: if resolved.args.is_empty() {
                    None
                } else {
                    Some(resolved.args)
                },
                working_dir: if resolved.working_dir.is_empty() {
                    None
                } else {
                    Some(resolved.working_dir)
                },
                uwp_aumid: None,
                description: if resolved.description.is_empty() {
                    source.label().to_string()
                } else {
                    resolved.description
                },
                aliases,
                source,
                base_priority,
            });
        }
    }
}

fn scan_shims_dir(dir: &Path, out: &mut Vec<AppEntry>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let empty_excludes: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            && !is_noisy_executable(&path, &empty_excludes)
        {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                out.push(AppEntry {
                    name: stem.to_string(),
                    target_path: path.to_string_lossy().to_string(),
                    lnk_path: None,
                    args: None,
                    working_dir: path.parent().map(|p| p.to_string_lossy().to_string()),
                    uwp_aumid: None,
                    description: AppSource::ScoopOrWinget.label().to_string(),
                    aliases: Vec::new(),
                    source: AppSource::ScoopOrWinget,
                    base_priority: 220,
                });
            }
        }
    }
}

#[cfg(windows)]
struct LnkInfo {
    target: String,
    args: String,
    working_dir: String,
    description: String,
}

#[cfg(windows)]
fn resolve_lnk(lnk_path: &Path) -> Option<LnkInfo> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
    use windows::Win32::System::Com::{
        CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;

        let wide: Vec<u16> = lnk_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; 1024];
        let mut find_data = WIN32_FIND_DATAW::default();
        let _ = link.GetPath(&mut target_buf, &mut find_data, 0);

        let mut args_buf = [0u16; 1024];
        let _ = link.GetArguments(&mut args_buf);

        let mut dir_buf = [0u16; 1024];
        let _ = link.GetWorkingDirectory(&mut dir_buf);

        let mut desc_buf = [0u16; 512];
        let _ = link.GetDescription(&mut desc_buf);

        Some(LnkInfo {
            target: wide_to_string(&target_buf),
            args: wide_to_string(&args_buf),
            working_dir: wide_to_string(&dir_buf),
            description: wide_to_string(&desc_buf),
        })
    }
}

#[cfg(windows)]
fn scan_registry_app_paths() -> Vec<AppEntry> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let mut out = Vec::new();
    let subkey: Vec<u16> = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\0"
        .encode_utf16()
        .collect();

    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(subkey.as_ptr()), None, KEY_READ, &mut hkey).is_err() {
                continue;
            }
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 260];
                let mut name_len = name_buf.len() as u32;
                let res = RegEnumKeyExW(
                    hkey,
                    idx,
                    Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    None,
                    None,
                    None,
                );
                if res.is_err() {
                    break;
                }
                idx += 1;

                let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let mut sub_hkey = HKEY::default();
                let mut sub_wide: Vec<u16> = key_name.encode_utf16().chain(Some(0)).collect();
                if RegOpenKeyExW(
                    hkey,
                    PCWSTR(sub_wide.as_mut_ptr()),
                    None,
                    KEY_READ,
                    &mut sub_hkey,
                )
                .is_err()
                {
                    continue;
                }

                let mut data_buf = [0u16; 1024];
                let mut data_size = (data_buf.len() * 2) as u32;
                let mut val_type = REG_VALUE_TYPE::default();
                if RegQueryValueExW(
                    sub_hkey,
                    PCWSTR::null(),
                    None,
                    Some(&mut val_type),
                    Some(data_buf.as_mut_ptr() as *mut u8),
                    Some(&mut data_size),
                )
                .is_ok()
                    && (val_type == REG_SZ || val_type == REG_EXPAND_SZ)
                {
                    let raw = wide_to_string(&data_buf)
                        .trim_matches('"')
                        .trim()
                        .to_string();
                    let expanded = expand_env_vars(&raw);
                    let p = PathBuf::from(&expanded);
                    if p.is_file() {
                        let stem = p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&key_name)
                            .to_string();
                        let pe = read_pe_metadata(&p);
                        let display = pe
                            .product_name
                            .clone()
                            .or(pe.file_description.clone())
                            .unwrap_or_else(|| stem.clone());
                        let mut aliases = vec![stem];
                        if let Some(k) = key_name.strip_suffix(".exe") {
                            aliases.push(k.to_string());
                        }
                        out.push(AppEntry {
                            name: display,
                            target_path: expanded,
                            lnk_path: None,
                            args: None,
                            working_dir: p.parent().map(|d| d.to_string_lossy().to_string()),
                            uwp_aumid: None,
                            description: pe
                                .file_description
                                .unwrap_or_else(|| AppSource::AppPaths.label().to_string()),
                            aliases,
                            source: AppSource::AppPaths,
                            base_priority: 260,
                        });
                    }
                }
                let _ = RegCloseKey(sub_hkey);
            }
            let _ = RegCloseKey(hkey);
        }
    }
    out
}

#[cfg(windows)]
fn scan_uwp_apps() -> Vec<AppEntry> {
    use windows::core::{Interface, GUID};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::UI::Shell::PropertiesSystem::GPS_DEFAULT;
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
        SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
    };

    // Windows 标准 System.AppUserModel.ID 属性键 ({9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5)
    const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
        pid: 5,
    };

    let mut out = Vec::new();
    unsafe {
        let Ok(folder): windows::core::Result<IShellItem> =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
        else {
            return out;
        };

        let Ok(enumerator): windows::core::Result<IEnumShellItems> =
            folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return out;
        };

        let mut items = [None; 1];
        let mut fetched = 0u32;
        while enumerator.Next(&mut items, Some(&mut fetched)).is_ok() && fetched == 1 {
            if let Some(item) = items[0].take() {
                let Ok(name_pwstr) = item.GetDisplayName(SIGDN_NORMALDISPLAY) else {
                    continue;
                };
                let name = name_pwstr.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(name_pwstr.0 as *const _));

                if name.trim().is_empty() {
                    continue;
                }

                // 读取 AppUserModelID，仅收录真正的 UWP/MSIX 应用（含 '!' 标识）
                if let Ok(item2) = item.cast::<IShellItem2>() {
                    if let Ok(store) = item2.GetPropertyStore(GPS_DEFAULT) {
                        if let Some(aumid) = read_prop_string(&store, &PKEY_APP_USER_MODEL_ID) {
                            if aumid.contains('!') {
                                out.push(AppEntry {
                                    name,
                                    target_path: format!("shell:AppsFolder\\{}", aumid),
                                    lnk_path: None,
                                    args: None,
                                    working_dir: None,
                                    uwp_aumid: Some(aumid),
                                    description: AppSource::Uwp.label().to_string(),
                                    aliases: Vec::new(),
                                    source: AppSource::Uwp,
                                    base_priority: 320,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(windows)]
unsafe fn read_prop_string(
    store: &windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore,
    key: &windows::Win32::Foundation::PROPERTYKEY,
) -> Option<String> {
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;

    let prop = store.GetValue(key).ok()?;
    let pwstr = PropVariantToStringAlloc(&prop).ok()?;
    let text = pwstr.to_string().ok()?;
    windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0 as *const _));
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(windows)]
fn expand_env_vars(input: &str) -> String {
    use windows::core::PCWSTR;
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;

    if !input.contains('%') {
        return input.to_string();
    }
    let wide: Vec<u16> = input.encode_utf16().chain(Some(0)).collect();
    let mut buf = [0u16; 1024];
    unsafe {
        let len = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buf));
        if len > 0 && (len as usize) <= buf.len() {
            return wide_to_string(&buf);
        }
    }
    input.to_string()
}

#[cfg(windows)]
fn wide_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}
