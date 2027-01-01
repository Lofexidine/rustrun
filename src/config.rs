use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// 应用主题模式
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::System
    }
}

/// 常规设置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    /// 唤起热键，例如 "Alt+Space"、"Ctrl+Space"
    pub hotkey: String,
    /// 外观主题
    pub theme: ThemeMode,
    /// 单次最多展示的候选条目数
    pub max_results: usize,
    /// 是否开机自启
    pub autostart: bool,
    /// 隐藏浮窗后是否执行轻度工作集内存裁剪
    pub trim_memory_on_hide: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".to_string(),
            theme: ThemeMode::System,
            max_results: 8,
            autostart: false,
            trim_memory_on_hide: true,
        }
    }
}

/// 绿色免安装软件扫描设置
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PortableConfig {
    /// 自定义绿色软件扫描根目录
    pub scan_dirs: Vec<String>,
    /// 自定义目录最大递归深度
    pub max_depth: usize,
    /// 是否借助运行中的 Everything 自动发现非系统盘绿色 .exe
    pub use_everything_discovery: bool,
    /// 排除文件名或路径关键词（不区分大小写）
    pub exclude_patterns: Vec<String>,
}

impl Default for PortableConfig {
    fn default() -> Self {
        Self {
            scan_dirs: Vec::new(),
            max_depth: 3,
            use_everything_discovery: true,
            exclude_patterns: vec![
                "unins".into(),
                "uninstall".into(),
                "setup".into(),
                "install".into(),
                "updater".into(),
                "update".into(),
                "crashpad".into(),
                "crashreporter".into(),
                "helper".into(),
                "elevat".into(),
                "vcredist".into(),
                "dxsetup".into(),
                "qtwebengineprocess".into(),
                "notification_helper".into(),
                "chrmstp".into(),
                "squirrel".into(),
                "nacl64".into(),
            ],
        }
    }
}

/// Everything 集成配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EverythingConfig {
    /// 是否启用 Everything 搜索
    pub enabled: bool,
    /// 全局输入时是否异步混排 Everything 文件结果
    pub global_mixed: bool,
    /// 全局混排时 Everything 最多返回条目数
    pub global_max_results: usize,
    /// 前缀独占模式最多返回条目数
    pub prefix_max_results: usize,
    /// 独占触发前缀（输入 "f " 或 "ev "）
    pub prefixes: Vec<String>,
    /// 实例名："auto"（优先 1.5a 回退 1.4）或指定实例名
    pub instance: String,
    /// 异步查询防抖毫秒数
    pub debounce_ms: u64,
}

impl Default for EverythingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            global_mixed: true,
            global_max_results: 5,
            prefix_max_results: 25,
            prefixes: vec!["f".into(), "ev".into()],
            instance: "auto".into(),
            debounce_ms: 120,
        }
    }
}

/// 内置插件开关与前缀设置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginsConfig {
    pub apps_enabled: bool,
    pub calculator_enabled: bool,
    pub unit_converter_enabled: bool,
    pub system_cmd_enabled: bool,
    pub window_walker_enabled: bool,
    pub window_walker_prefix: String,
    pub shell_enabled: bool,
    pub shell_prefix: String,
    pub win_settings_enabled: bool,
    pub web_search_enabled: bool,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            apps_enabled: true,
            calculator_enabled: true,
            unit_converter_enabled: true,
            system_cmd_enabled: true,
            window_walker_enabled: true,
            window_walker_prefix: "w".into(),
            shell_enabled: true,
            shell_prefix: ">".into(),
            win_settings_enabled: true,
            web_search_enabled: true,
        }
    }
}

/// 网页搜索引擎或快捷网址
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebShortcut {
    /// 触发关键词（例如 "g", "b", "gh"）
    pub keyword: String,
    /// 显示名称
    pub name: String,
    /// URL 模板，包含 `{q}` 时作为搜索引擎，否则作为直达网址
    pub url_template: String,
}

/// 全局应用配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub portable: PortableConfig,
    pub everything: EverythingConfig,
    pub plugins: PluginsConfig,
    pub web_shortcuts: Vec<WebShortcut>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            portable: PortableConfig::default(),
            everything: EverythingConfig::default(),
            plugins: PluginsConfig::default(),
            web_shortcuts: vec![
                WebShortcut {
                    keyword: "g".into(),
                    name: "Google 搜索".into(),
                    url_template: "https://www.google.com/search?q={q}".into(),
                },
                WebShortcut {
                    keyword: "b".into(),
                    name: "百度搜索".into(),
                    url_template: "https://www.baidu.com/s?wd={q}".into(),
                },
                WebShortcut {
                    keyword: "bd".into(),
                    name: "Bing 搜索".into(),
                    url_template: "https://www.bing.com/search?q={q}".into(),
                },
                WebShortcut {
                    keyword: "gh".into(),
                    name: "GitHub 搜索".into(),
                    url_template: "https://github.com/search?q={q}".into(),
                },
                WebShortcut {
                    keyword: "bl".into(),
                    name: "哔哩哔哩搜索".into(),
                    url_template: "https://search.bilibili.com/all?keyword={q}".into(),
                },
            ],
        }
    }
}

/// 运行期数据目录与配置文件路径（支持便携模式优先）
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub portable: bool,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub index_cache_file: PathBuf,
    pub frecency_file: PathBuf,
}

impl AppPaths {
    /// 解析当前运行环境的路径：
    /// 若 exe 同目录存在 `config.toml` 或 `portable` 标记文件，则启用便携模式。
    pub fn resolve() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::resolve_from_exe_dir(&exe_dir)
    }

    pub fn resolve_from_exe_dir(exe_dir: &Path) -> Self {
        let portable_cfg = exe_dir.join("config.toml");
        let portable_marker = exe_dir.join("portable");
        if portable_cfg.exists() || portable_marker.exists() {
            let data_dir = exe_dir.join("data");
            return Self {
                portable: true,
                config_file: portable_cfg,
                index_cache_file: data_dir.join("index_cache.json"),
                frecency_file: data_dir.join("frecency.json"),
                data_dir,
            };
        }

        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| exe_dir.to_path_buf())
            .join("rustrun");
        let local_appdata = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| appdata.clone())
            .join("rustrun");

        Self {
            portable: false,
            config_file: appdata.join("config.toml"),
            index_cache_file: local_appdata.join("index_cache.json"),
            frecency_file: local_appdata.join("frecency.json"),
            data_dir: local_appdata,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        if let Some(parent) = self.config_file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir_all(&self.data_dir)?;
        Ok(())
    }
}

impl AppConfig {
    /// 从磁盘加载配置；若文件不存在则自动生成带注释的默认配置
    pub fn load_or_create(paths: &AppPaths) -> Self {
        let _ = paths.ensure_dirs();
        if let Ok(content) = fs::read_to_string(&paths.config_file) {
            if let Ok(cfg) = toml::from_str::<AppConfig>(&content) {
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save(&paths.config_file);
        cfg
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let header = "# RustRun 配置文件（支持图形设置窗口修改，也可直接编辑后保存生效）\n\n";
        let body = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, format!("{}{}", header, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_toml() {
        let cfg = AppConfig::default();
        let s = toml::to_string_pretty(&cfg).expect("序列化 TOML 失败");
        let parsed: AppConfig = toml::from_str(&s).expect("反序列化 TOML 失败");
        assert_eq!(parsed.general.hotkey, "Alt+Space");
        assert_eq!(parsed.everything.prefixes, vec!["f", "ev"]);
        assert!(parsed.portable.use_everything_discovery);
        assert!(!parsed.web_shortcuts.is_empty());
    }

    #[test]
    fn portable_mode_detection() {
        let tmp = std::env::temp_dir().join("rustrun_test_portable");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("portable"), "").unwrap();

        let paths = AppPaths::resolve_from_exe_dir(&tmp);
        assert!(paths.portable);
        assert_eq!(paths.config_file, tmp.join("config.toml"));
        assert_eq!(paths.data_dir, tmp.join("data"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
