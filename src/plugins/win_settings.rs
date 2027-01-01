use crate::config::AppConfig;
use crate::core::model::{BuiltInIcon, IconKey, ResultAction, SearchResult};
use crate::core::pinyin::{PinyinIndex, PreparedQuery};
use crate::plugins::{Plugin, QueryContext};
use std::sync::OnceLock;

/// 单条 Windows 设置入口及其预编译拼音索引
struct SettingsEntry {
    /// 中文展示标题
    title: &'static str,
    /// `ms-settings:` URI
    uri: &'static str,
    /// 标题拼音索引（支持全拼/首字母/多音字）
    title_index: PinyinIndex,
    /// 关键词索引（英文子串与中文别名匹配）
    keyword_index: PinyinIndex,
}

impl SettingsEntry {
    fn new(title: &'static str, uri: &'static str, keywords: &'static str) -> Self {
        Self {
            title,
            uri,
            title_index: PinyinIndex::new(title),
            keyword_index: PinyinIndex::new(keywords),
        }
    }
}

/// 主分类入口的排序加成，保证 `wangluo` → 网络和 Internet 等核心入口优先于其子项
fn core_entry_boost(uri: &str) -> i32 {
    match uri {
        // Windows 安全中心在中文搜索中常与“隐私和安全性”竞争，给予更高加成
        "ms-settings:windowsdefender" => 150,
        // “Windows 更新”含英文前缀，拼音“gengxin”命中位置靠后，单独提高加成压过子项
        "ms-settings:windowsupdate" => 300,
        "ms-settings:display"
        | "ms-settings:sound"
        | "ms-settings:notifications"
        | "ms-settings:powersleep"
        | "ms-settings:storagesense"
        | "ms-settings:multitasking"
        | "ms-settings:clipboard"
        | "ms-settings:about"
        | "ms-settings:bluetooth"
        | "ms-settings:printers"
        | "ms-settings:network"
        | "ms-settings:network-wifi"
        | "ms-settings:network-ethernet"
        | "ms-settings:network-vpn"
        | "ms-settings:network-proxy"
        | "ms-settings:personalization"
        | "ms-settings:personalization-colors"
        | "ms-settings:themes"
        | "ms-settings:lockscreen"
        | "ms-settings:taskbar"
        | "ms-settings:fonts"
        | "ms-settings:appsfeatures"
        | "ms-settings:defaultapps"
        | "ms-settings:startupapps"
        | "ms-settings:accounts"
        | "ms-settings:dateandtime"
        | "ms-settings:keyboard"
        | "ms-settings:regionformatting"
        | "ms-settings:gaming-gamemode"
        | "ms-settings:easeofaccess"
        | "ms-settings:privacy"
        | "ms-settings:privacy-camera"
        | "ms-settings:privacy-microphone"
        | "ms-settings:developers"
        | "ms-settings:recovery" => 80,
        _ => 0,
    }
}

/// 全局只初始化一次的 Windows 高频设置入口表（约 55+ 项）
fn settings_table() -> &'static [SettingsEntry] {
    static TABLE: OnceLock<Vec<SettingsEntry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        vec![
            // ==================== 系统 / 显示 / 声音 / 通知 / 电源 / 存储 ====================
            SettingsEntry::new(
                "显示",
                "ms-settings:display",
                "display screen monitor resolution brightness 显示",
            ),
            SettingsEntry::new(
                "夜间模式",
                "ms-settings:nightlight",
                "night light nightlight blue light 护眼",
            ),
            SettingsEntry::new(
                "声音",
                "ms-settings:sound",
                "sound audio volume speaker output 声音",
            ),
            SettingsEntry::new(
                "音量混合器",
                "ms-settings:apps-volume",
                "volume mixer app volume 音量",
            ),
            SettingsEntry::new(
                "通知和操作",
                "ms-settings:notifications",
                "notifications actions notification 通知",
            ),
            SettingsEntry::new(
                "电源和睡眠",
                "ms-settings:powersleep",
                "power sleep screen timeout power and sleep 电源",
            ),
            SettingsEntry::new(
                "电池使用情况",
                "ms-settings:batterysaver-usagedetails",
                "battery usage battery details battery saver 电池",
            ),
            SettingsEntry::new(
                "存储",
                "ms-settings:storagesense",
                "storage disk space sense 存储",
            ),
            SettingsEntry::new(
                "多任务处理",
                "ms-settings:multitasking",
                "multitasking snap windows 多任务",
            ),
            SettingsEntry::new(
                "剪贴板",
                "ms-settings:clipboard",
                "clipboard history copy paste 剪贴板",
            ),
            SettingsEntry::new(
                "关于",
                "ms-settings:about",
                "about system info device specifications windows specifications 系统 系统信息",
            ),
            // ==================== 蓝牙与设备 / 打印机 / 鼠标 / 触摸板 ====================
            SettingsEntry::new(
                "蓝牙和其他设备",
                "ms-settings:bluetooth",
                "bluetooth devices bluetooth and other devices pair 蓝牙 设备",
            ),
            SettingsEntry::new(
                "打印机和扫描仪",
                "ms-settings:printers",
                "printers scanners print scan 打印机",
            ),
            SettingsEntry::new(
                "鼠标",
                "ms-settings:mousetouchpad",
                "mouse pointer cursor 鼠标",
            ),
            SettingsEntry::new(
                "触摸板",
                "ms-settings:devices-touchpad",
                "touchpad touch pad gestures 触摸板",
            ),
            // ==================== 网络和 Internet ====================
            SettingsEntry::new(
                "网络和 Internet",
                "ms-settings:network",
                "network internet network and internet 网络",
            ),
            SettingsEntry::new(
                "WLAN",
                "ms-settings:network-wifi",
                "wlan wifi wireless 无线网 无线",
            ),
            SettingsEntry::new(
                "以太网",
                "ms-settings:network-ethernet",
                "ethernet lan wired 以太网",
            ),
            SettingsEntry::new(
                "VPN",
                "ms-settings:network-vpn",
                "vpn virtual private network 虚拟专用网络",
            ),
            SettingsEntry::new(
                "代理",
                "ms-settings:network-proxy",
                "proxy 代理服务器",
            ),
            SettingsEntry::new(
                "移动热点",
                "ms-settings:network-mobilehotspot",
                "mobile hotspot tethering 热点",
            ),
            // ==================== 个性化 ====================
            SettingsEntry::new(
                "个性化",
                "ms-settings:personalization",
                "personalization personalize 个性化",
            ),
            SettingsEntry::new(
                "背景",
                "ms-settings:personalization-background",
                "background wallpaper picture 背景 壁纸",
            ),
            SettingsEntry::new(
                "颜色",
                "ms-settings:personalization-colors",
                "colors color accent dark light mode 颜色",
            ),
            SettingsEntry::new(
                "主题",
                "ms-settings:themes",
                "themes theme 主题",
            ),
            SettingsEntry::new(
                "锁屏界面",
                "ms-settings:lockscreen",
                "lock screen lockscreen 锁屏",
            ),
            SettingsEntry::new(
                "任务栏",
                "ms-settings:taskbar",
                "taskbar 任务栏",
            ),
            SettingsEntry::new(
                "开始",
                "ms-settings:personalization-start",
                "start menu start 开始菜单",
            ),
            SettingsEntry::new(
                "字体",
                "ms-settings:fonts",
                "fonts font 字体",
            ),
            // ==================== 应用 ====================
            SettingsEntry::new(
                "应用和功能（已安装的应用）",
                "ms-settings:appsfeatures",
                "apps features installed apps uninstall 应用 已安装应用 已安装的应用",
            ),
            SettingsEntry::new(
                "默认应用",
                "ms-settings:defaultapps",
                "default apps default applications 默认应用",
            ),
            SettingsEntry::new(
                "启动应用",
                "ms-settings:startupapps",
                "startup apps startup 启动应用 开机启动",
            ),
            // ==================== 账户 ====================
            SettingsEntry::new(
                "账户",
                "ms-settings:accounts",
                "accounts account 账户",
            ),
            SettingsEntry::new(
                "账户信息",
                "ms-settings:yourinfo",
                "your info account info profile 账户信息",
            ),
            SettingsEntry::new(
                "登录选项",
                "ms-settings:signinoptions",
                "sign in options signin password pin hello 登录选项",
            ),
            SettingsEntry::new(
                "电子邮件和账户",
                "ms-settings:emailandaccounts",
                "email accounts email and accounts 电子邮件",
            ),
            // ==================== 时间和语言 / 输入法 / 区域 ====================
            SettingsEntry::new(
                "时间和语言",
                "ms-settings:dateandtime",
                "time language date time time and language 时间和语言",
            ),
            SettingsEntry::new(
                "输入法",
                "ms-settings:keyboard",
                "input method ime keyboard typing 输入法 键盘",
            ),
            SettingsEntry::new(
                "区域格式",
                "ms-settings:regionformatting",
                "region format regional format 区域 区域格式",
            ),
            SettingsEntry::new(
                "语音",
                "ms-settings:speech",
                "speech voice speech recognition 语音",
            ),
            // ==================== 游戏 ====================
            SettingsEntry::new(
                "Xbox Game Bar",
                "ms-settings:gaming-gamebar",
                "xbox game bar gaming game bar 游戏栏",
            ),
            SettingsEntry::new(
                "游戏模式",
                "ms-settings:gaming-gamemode",
                "game mode gaming 游戏模式",
            ),
            // ==================== 辅助功能 ====================
            SettingsEntry::new(
                "辅助功能",
                "ms-settings:easeofaccess",
                "ease of access accessibility 辅助功能 轻松使用",
            ),
            SettingsEntry::new(
                "辅助显示",
                "ms-settings:easeofaccess-display",
                "accessibility display high contrast 辅助显示",
            ),
            SettingsEntry::new(
                "讲述人",
                "ms-settings:easeofaccess-narrator",
                "narrator screen reader 讲述人",
            ),
            SettingsEntry::new(
                "放大镜",
                "ms-settings:easeofaccess-magnifier",
                "magnifier 放大镜",
            ),
            SettingsEntry::new(
                "高对比度",
                "ms-settings:easeofaccess-highcontrast",
                "high contrast 高对比度",
            ),
            // ==================== 隐私和安全性 ====================
            SettingsEntry::new(
                "隐私和安全性",
                "ms-settings:privacy",
                "privacy security privacy and security 隐私 隐私和安全性",
            ),
            SettingsEntry::new(
                "Windows 安全中心",
                "ms-settings:windowsdefender",
                "windows defender security antivirus firewall 安全中心 Windows安全",
            ),
            SettingsEntry::new(
                "相机",
                "ms-settings:privacy-camera",
                "camera webcam 相机 摄像头",
            ),
            SettingsEntry::new(
                "麦克风",
                "ms-settings:privacy-microphone",
                "microphone mic 麦克风",
            ),
            SettingsEntry::new(
                "位置",
                "ms-settings:privacy-location",
                "location gps 位置 定位",
            ),
            // ==================== Windows 更新 / 开发者选项 / 恢复 ====================
            SettingsEntry::new(
                "Windows 更新",
                "ms-settings:windowsupdate",
                "windows update 更新 Windows更新",
            ),
            SettingsEntry::new(
                "更新历史记录",
                "ms-settings:windowsupdate-history",
                "update history windows update history 更新历史记录",
            ),
            SettingsEntry::new(
                "高级更新选项",
                "ms-settings:windowsupdate-options",
                "advanced update options update 高级更新选项",
            ),
            SettingsEntry::new(
                "开发者选项",
                "ms-settings:developers",
                "developer options developer mode developers 开发者选项 开发者",
            ),
            SettingsEntry::new(
                "恢复",
                "ms-settings:recovery",
                "recovery reset this pc 恢复 重置",
            ),
        ]
    })
}

/// Windows `ms-settings:` 系统设置跳转插件（中英文+拼音检索）
pub struct WinSettingsPlugin;

impl WinSettingsPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WinSettingsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for WinSettingsPlugin {
    fn id(&self) -> &'static str {
        "win_settings"
    }

    fn name(&self) -> &'static str {
        "Windows 设置"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.win_settings_enabled
    }

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        let query = ctx.trimmed.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let prepared = PreparedQuery::new(query);

        let mut results = Vec::new();
        for entry in settings_table() {
            let title_match = entry.title_index.match_prepared(&prepared);
            let keyword_match = entry.keyword_index.match_prepared(&prepared);

            let mut best_score = i32::MIN;
            let mut matched_indices = Vec::new();

            if let Some(m) = &title_match {
                best_score = m.score;
                matched_indices = m.matched_indices.clone();
            }
            if let Some(m) = &keyword_match {
                // 关键词命中略低于标题直接命中
                let score = m.score - 25;
                if score > best_score {
                    best_score = score;
                    matched_indices = Vec::new();
                }
            }
            if best_score == i32::MIN {
                continue;
            }

            results.push(SearchResult {
                id: format!("win_settings:{}", entry.uri),
                plugin_id: "win_settings",
                title: entry.title.to_string(),
                subtitle: format!("打开 Windows 设置：{}", entry.uri),
                icon: IconKey::BuiltIn(BuiltInIcon::Settings),
                score: 850 + best_score + core_entry_boost(entry.uri),
                matched_indices,
                require_confirm: false,
                primary_action: ResultAction::OpenSettingsUri {
                    uri: entry.uri.to_string(),
                },
                secondary_actions: Vec::new(),
            });
        }

        results.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.title.cmp(&b.title))
        });
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frecency::FrecencyStore;
    use crate::indexer::AppCatalog;

    fn query_settings(input: &str) -> Vec<SearchResult> {
        let cfg = AppConfig::default();
        let catalog = AppCatalog::default();
        let frecency = FrecencyStore::default();
        let ctx = QueryContext {
            raw: input,
            trimmed: input.trim(),
            config: &cfg,
            catalog: &catalog,
            frecency: &frecency,
        };
        WinSettingsPlugin::new().query(&ctx)
    }

    fn uri_of(r: &SearchResult) -> &str {
        match &r.primary_action {
            ResultAction::OpenSettingsUri { uri } => uri.as_str(),
            other => panic!("主动作应为 OpenSettingsUri，实际为 {:?}", other),
        }
    }

    #[test]
    fn table_has_about_sixty_entries() {
        let count = settings_table().len();
        assert!(count >= 55, "设置入口数量应不少于 55，实际为 {}", count);
        assert!(count <= 70, "设置入口数量接近 55，实际为 {}", count);
        // URI 不重复
        let mut uris: Vec<&str> = settings_table().iter().map(|e| e.uri).collect();
        uris.sort_unstable();
        uris.dedup();
        assert_eq!(uris.len(), count, "设置 URI 应保持唯一");
    }

    #[test]
    fn required_categories_are_present() {
        let required_uris = [
            "ms-settings:display",
            "ms-settings:sound",
            "ms-settings:notifications",
            "ms-settings:powersleep",
            "ms-settings:storagesense",
            "ms-settings:multitasking",
            "ms-settings:clipboard",
            "ms-settings:about",
            "ms-settings:bluetooth",
            "ms-settings:printers",
            "ms-settings:mousetouchpad",
            "ms-settings:devices-touchpad",
            "ms-settings:network",
            "ms-settings:network-wifi",
            "ms-settings:network-ethernet",
            "ms-settings:network-vpn",
            "ms-settings:network-proxy",
            "ms-settings:personalization",
            "ms-settings:personalization-colors",
            "ms-settings:themes",
            "ms-settings:lockscreen",
            "ms-settings:taskbar",
            "ms-settings:fonts",
            "ms-settings:appsfeatures",
            "ms-settings:defaultapps",
            "ms-settings:startupapps",
            "ms-settings:accounts",
            "ms-settings:dateandtime",
            "ms-settings:keyboard",
            "ms-settings:regionformatting",
            "ms-settings:gaming-gamebar",
            "ms-settings:gaming-gamemode",
            "ms-settings:easeofaccess",
            "ms-settings:privacy",
            "ms-settings:windowsdefender",
            "ms-settings:privacy-camera",
            "ms-settings:privacy-microphone",
            "ms-settings:windowsupdate",
            "ms-settings:developers",
            "ms-settings:recovery",
        ];
        for uri in required_uris {
            assert!(
                settings_table().iter().any(|e| e.uri == uri),
                "缺少设置入口 {}",
                uri
            );
        }
    }

    #[test]
    fn pinyin_examples_match_expected_entries() {
        let r = query_settings("lanya");
        assert!(!r.is_empty());
        assert_eq!(uri_of(&r[0]), "ms-settings:bluetooth");
        assert!(r[0].title.contains("蓝牙和设备") || r[0].title.contains("蓝牙和其他设备"));

        let r = query_settings("wangluo");
        assert!(!r.is_empty());
        assert_eq!(uri_of(&r[0]), "ms-settings:network");
        assert_eq!(r[0].title, "网络和 Internet");

        let r = query_settings("daili");
        assert!(!r.is_empty());
        assert_eq!(uri_of(&r[0]), "ms-settings:network-proxy");

        let r = query_settings("xianshi");
        assert!(!r.is_empty());
        assert_eq!(uri_of(&r[0]), "ms-settings:display");

        let r = query_settings("shengyin");
        assert!(!r.is_empty());
        assert_eq!(uri_of(&r[0]), "ms-settings:sound");
    }

    #[test]
    fn pinyin_initials_and_full_pinyin() {
        assert_eq!(uri_of(&query_settings("xs")[0]), "ms-settings:display");
        assert_eq!(uri_of(&query_settings("shengyin")[0]), "ms-settings:sound");
        assert_eq!(uri_of(&query_settings("jtb")[0]), "ms-settings:clipboard");
        assert_eq!(uri_of(&query_settings("gy")[0]), "ms-settings:about");
        assert_eq!(uri_of(&query_settings("ly")[0]), "ms-settings:bluetooth");
        assert_eq!(uri_of(&query_settings("zt")[0]), "ms-settings:themes");
        assert_eq!(
            uri_of(&query_settings("gengxin")[0]),
            "ms-settings:windowsupdate"
        );
        assert_eq!(uri_of(&query_settings("huifu")[0]), "ms-settings:recovery");
        assert_eq!(uri_of(&query_settings("kaifazhe")[0]), "ms-settings:developers");
        assert_eq!(uri_of(&query_settings("zhanghu")[0]), "ms-settings:accounts");
        assert_eq!(uri_of(&query_settings("shurufa")[0]), "ms-settings:keyboard");
        assert_eq!(uri_of(&query_settings("yinsi")[0]), "ms-settings:privacy");
        assert_eq!(
            uri_of(&query_settings("anquan")[0]),
            "ms-settings:windowsdefender"
        );
    }

    #[test]
    fn english_keywords_match() {
        let cases = [
            ("bluetooth", "ms-settings:bluetooth"),
            ("proxy", "ms-settings:network-proxy"),
            ("wifi", "ms-settings:network-wifi"),
            ("vpn", "ms-settings:network-vpn"),
            ("wallpaper", "ms-settings:personalization-background"),
            ("default apps", "ms-settings:defaultapps"),
            ("startup apps", "ms-settings:startupapps"),
            ("windows update", "ms-settings:windowsupdate"),
            ("developer options", "ms-settings:developers"),
            ("recovery", "ms-settings:recovery"),
            ("microphone", "ms-settings:privacy-microphone"),
            ("camera", "ms-settings:privacy-camera"),
            ("fonts", "ms-settings:fonts"),
            ("printer", "ms-settings:printers"),
            ("touchpad", "ms-settings:devices-touchpad"),
        ];
        for (query, expected_uri) in cases {
            let results = query_settings(query);
            assert!(!results.is_empty(), "查询 {:?} 应有结果", query);
            assert_eq!(
                uri_of(&results[0]),
                expected_uri,
                "查询 {:?} 的首个结果不正确",
                query
            );
        }
    }

    #[test]
    fn result_fields_are_correct() {
        let results = query_settings("daili");
        let r = &results[0];
        assert_eq!(r.plugin_id, "win_settings");
        assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::Settings));
        assert_eq!(r.title, "代理");
        assert!(r.subtitle.contains("ms-settings:network-proxy"));
        assert!(!r.require_confirm);
        assert!(r.score > 850);
        assert!(query_settings("").is_empty());
    }
}
