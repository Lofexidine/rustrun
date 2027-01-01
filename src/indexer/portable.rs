use crate::config::PortableConfig;
use crate::everything::ipc::EverythingClient;
use crate::indexer::app_entry::{AppEntry, AppSource};
use crate::indexer::pe_meta::read_pe_metadata;
use std::fs;
use std::path::{Path, PathBuf};

/// 永远跳过的系统与开发噪音目录名（小写）
const IGNORED_DIR_NAMES: &[&str] = &[
    "windows",
    "$recycle.bin",
    "system volume information",
    "node_modules",
    ".git",
    ".hg",
    ".svn",
    "__pycache__",
    "target",
    "obj",
    "cache",
    "caches",
    "temp",
    "tmp",
    "logs",
    "log",
    "crashdumps",
    "locales",
    "resources",
    "winsxs",
    "servicing",
    "installer",
    "package cache",
    "driverstore",
    "syswow64",
    "system32",
];

/// 判断某个 .exe 是否属于噪音辅助程序（卸载器、更新器、崩溃上报、运行库安装等）
pub fn is_noisy_executable(path: &Path, exclude_patterns: &[String]) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return true;
    };
    let stem_lower = stem.to_ascii_lowercase();
    let full_lower = path.to_string_lossy().to_ascii_lowercase();

    // 过滤明显属于系统底层或开发构建产物的目录
    for comp in path.components() {
        let name = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
        if IGNORED_DIR_NAMES.iter().any(|&ig| ig == name) {
            return true;
        }
    }

    // 过滤配置黑名单关键词
    for pat in exclude_patterns {
        let p = pat.trim().to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        if stem_lower.contains(&p) {
            return true;
        }
    }

    // 过滤极短无意义名或纯数字临时文件名
    if stem_lower.len() <= 1 || stem_lower.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }

    // 过滤明显在 AppData 临时/缓存里的可执行文件
    if full_lower.contains("\\appdata\\local\\temp\\")
        || full_lower.contains("\\appdata\\local\\packages\\")
    {
        return true;
    }

    false
}

/// 启发式计算绿色程序主可执行文件的权重加分：
/// 若父目录名与可执行文件名高度重合（例如 `D:\Tools\PotPlayer\PotPlayerMini64.exe`），显著加权
pub fn portable_main_exe_bonus(path: &Path) -> i32 {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let parent_name = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let clean_stem = strip_arch_suffix(&stem);
    let clean_parent = strip_arch_suffix(&parent_name);

    if !clean_stem.is_empty() && !clean_parent.is_empty() {
        if clean_stem == clean_parent {
            return 140;
        }
        if clean_stem.contains(&clean_parent) || clean_parent.contains(&clean_stem) {
            return 90;
        }
    }
    0
}

fn strip_arch_suffix(name: &str) -> String {
    let mut s = name.to_string();
    for suffix in [
        "64", "32", "_x64", "-x64", "_x86", "-x86", "x64", "x86", "mini", "portable", "-portable",
        "_portable",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            if stripped.len() >= 2 {
                s = stripped.to_string();
            }
        }
    }
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// 将发现的绿色 `.exe` 构建为带 PE 元数据与多别名的 `AppEntry`
pub fn build_portable_entry(path: &Path, source: AppSource) -> Option<AppEntry> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let parent_dir = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string());

    let pe = read_pe_metadata(path);

    // 优先使用清晰的 PE FileDescription / ProductName（如含中文或可读软件名），同时保留 exe 文件名作为别名
    let mut aliases: Vec<String> = vec![stem.clone()];
    let mut display_name = stem.clone();
    let mut description = String::new();

    if let Some(desc) = pe.file_description {
        if is_useful_display_name(&desc) {
            description = desc.clone();
            if contains_cjk(&desc) {
                display_name = desc;
            } else {
                aliases.push(desc);
            }
        }
    }
    if let Some(prod) = pe.product_name {
        if is_useful_display_name(&prod) {
            if !contains_cjk(&display_name) && contains_cjk(&prod) {
                display_name = prod.clone();
            } else if !prod.eq_ignore_ascii_case(&display_name) {
                aliases.push(prod.clone());
            }
            if description.is_empty() {
                description = prod;
            }
        }
    }

    // 父目录名常常包含中文或版本号（例如 `D:\Portable\微信多开\WeChat.exe`），加入别名极大提升命中率
    if let Some(pdir) = parent_dir {
        if !pdir.eq_ignore_ascii_case(&display_name)
            && !aliases.iter().any(|a| a.eq_ignore_ascii_case(&pdir))
            && !matches!(
                pdir.to_ascii_lowercase().as_str(),
                "bin" | "app" | "apps" | "tools" | "portable" | "soft" | "software" | "program files"
            )
        {
            aliases.push(pdir);
        }
    }

    let base_priority = match source {
        AppSource::PortableCustomDir => 240 + portable_main_exe_bonus(path),
        AppSource::PortableEverything => 150 + portable_main_exe_bonus(path),
        _ => 180,
    };

    Some(AppEntry {
        name: display_name,
        target_path: path.to_string_lossy().to_string(),
        lnk_path: None,
        args: None,
        working_dir: path.parent().map(|p| p.to_string_lossy().to_string()),
        uwp_aumid: None,
        description,
        aliases,
        source,
        base_priority,
    })
}

fn is_useful_display_name(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.len() < 2 || trimmed.len() > 64 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    !lower.starts_with("todo:") && lower != "application" && lower != "microsoft"
}

fn contains_cjk(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

/// 递归扫描用户配置的绿色软件根目录
pub fn scan_custom_dirs(config: &PortableConfig) -> Vec<AppEntry> {
    let mut results = Vec::new();
    for dir_str in &config.scan_dirs {
        let dir = PathBuf::from(dir_str.trim());
        if dir.is_dir() {
            walk_portable_dir(&dir, 0, config.max_depth, &config.exclude_patterns, &mut results);
        }
    }
    results
}

fn walk_portable_dir(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    exclude_patterns: &[String],
    out: &mut Vec<AppEntry>,
) {
    if depth > max_depth {
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                let lower = name.to_ascii_lowercase();
                if IGNORED_DIR_NAMES.iter().any(|&ig| ig == lower) {
                    continue;
                }
            }
            walk_portable_dir(&path, depth + 1, max_depth, exclude_patterns, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            if !is_noisy_executable(&path, exclude_patterns) {
                if let Some(app) = build_portable_entry(&path, AppSource::PortableCustomDir) {
                    out.push(app);
                }
            }
        }
    }
}

/// 借助运行中的 Everything 快速发现非系统盘及常见工具目录下的绿色 `.exe`
/// 限制单次拉取上限，严格控制内存占用
pub fn discover_via_everything(
    client: &EverythingClient,
    config: &PortableConfig,
) -> Vec<AppEntry> {
    // 排除系统核心目录和常见构建目录，仅检索浅层/常规位置的可执行程序
    let query = "ext:exe !\"C:\\Windows\\\" !\"C:\\ProgramData\\\" !\"\\node_modules\\\" !\"\\$Recycle.Bin\\\" !\"\\WinSxS\\\" !\"\\target\\\" !\"\\Temp\\\" !\"\\Cache\\\"";
    let Ok(items) = client.query(query, 600) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in items {
        if item.is_folder {
            continue;
        }
        let path = PathBuf::from(&item.full_path);

        // 限制路径层级（根盘符下最多 4 层目录），避免深层 SDK/插件辅助进程污染
        let depth = path.components().count();
        if depth > 6 {
            continue;
        }

        if is_noisy_executable(&path, &config.exclude_patterns) {
            continue;
        }

        // 若未命中用户自定义目录且路径在 C:\Users\...\AppData\ 下，仅保留同名主程序
        let lower = item.full_path.to_ascii_lowercase();
        let bonus = portable_main_exe_bonus(&path);
        if lower.contains("\\appdata\\") && bonus == 0 {
            continue;
        }

        if let Some(app) = build_portable_entry(&path, AppSource::PortableEverything) {
            out.push(app);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_noisy_executables() {
        let cfg = PortableConfig::default();
        assert!(is_noisy_executable(
            Path::new(r"D:\Tools\App\unins000.exe"),
            &cfg.exclude_patterns
        ));
        assert!(is_noisy_executable(
            Path::new(r"D:\Tools\App\crashpad_handler.exe"),
            &cfg.exclude_patterns
        ));
        assert!(is_noisy_executable(
            Path::new(r"D:\Tools\App\Updater.exe"),
            &cfg.exclude_patterns
        ));
        assert!(is_noisy_executable(
            Path::new(r"D:\Code\proj\node_modules\esbuild\esbuild.exe"),
            &cfg.exclude_patterns
        ));
        assert!(!is_noisy_executable(
            Path::new(r"D:\Portable\PotPlayer\PotPlayerMini64.exe"),
            &cfg.exclude_patterns
        ));
    }

    #[test]
    fn boosts_same_name_main_exe() {
        let main_exe = Path::new(r"D:\Portable\PotPlayer\PotPlayerMini64.exe");
        let helper_exe = Path::new(r"D:\Portable\PotPlayer\LogViewer.exe");
        assert!(portable_main_exe_bonus(main_exe) > portable_main_exe_bonus(helper_exe));
        assert!(portable_main_exe_bonus(main_exe) >= 90);
    }
}
