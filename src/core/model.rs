use std::path::PathBuf;

/// 图标来源键，用于有界 LRU 图标缓存去重
#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub enum IconKey {
    /// 从本地文件路径或可执行文件/快捷方式提取系统图标
    FilePath(String),
    /// 内置语义图标（无磁盘访问，由 Direct2D 直接矢量绘制）
    BuiltIn(BuiltInIcon),
}

/// 内置语义矢量图标枚举
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum BuiltInIcon {
    App,
    PortableApp,
    File,
    Folder,
    Calculator,
    UnitConverter,
    SystemCmd,
    Window,
    Shell,
    Settings,
    Web,
    Info,
}

/// 搜索结果的执行动作类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultAction {
    /// 启动程序、快捷方式或打开文件
    Launch {
        target: String,
        args: Option<String>,
        working_dir: Option<String>,
        as_admin: bool,
    },
    /// 启动 UWP / MSIX 应用（通过 shell:AppsFolder\<AUMID>）
    LaunchUwp { aumid: String },
    /// 在资源管理器中定位并选中文件
    RevealInExplorer { path: PathBuf },
    /// 复制文本到系统剪贴板
    CopyText { text: String },
    /// 用默认浏览器打开 URL
    OpenUrl { url: String },
    /// 打开 Windows 设置 URI（ms-settings:...）
    OpenSettingsUri { uri: String },
    /// 执行 Shell 命令（PowerShell / CMD）
    RunShell { command: String, as_admin: bool },
    /// 切换到指定窗口句柄（HWND 原始值）
    ActivateWindow { hwnd: isize },
    /// 关闭指定窗口
    CloseWindow { hwnd: isize },
    /// 执行系统电源/维护命令
    SystemCommand { kind: SystemCommandKind },
    /// 仅填入查询文本（例如提示项或补全前缀）
    SetQueryText { text: String },
    /// 无操作（信息提示项）
    Noop,
}

/// 系统电源与维护命令类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemCommandKind {
    Lock,
    Sleep,
    Hibernate,
    Shutdown,
    Restart,
    SignOut,
    EmptyRecycleBin,
    RestartExplorer,
}

/// 辅助快捷动作（右键菜单 / 快捷键 / 右侧图标按钮）
#[derive(Debug, Clone)]
pub struct SecondaryAction {
    pub label: String,
    pub shortcut_hint: &'static str,
    pub action: ResultAction,
}

/// 单条搜索候选结果
#[derive(Debug, Clone)]
pub struct SearchResult {
    /// 唯一稳定标识（用于 Frecency 频次统计与去重）
    pub id: String,
    /// 来源插件标识
    pub plugin_id: &'static str,
    /// 主标题
    pub title: String,
    /// 副标题（路径 / 描述 / 计算过程）
    pub subtitle: String,
    /// 图标键
    pub icon: IconKey,
    /// 综合排序分（越高越靠前）
    pub score: i32,
    /// 标题中命中的字符索引（按 Unicode 标量 char 索引，供 DirectWrite 高亮）
    pub matched_indices: Vec<usize>,
    /// 是否需要二次回车确认（关机/重启等破坏性操作）
    pub require_confirm: bool,
    /// 回车执行的主动作
    pub primary_action: ResultAction,
    /// 辅助动作列表（管理员运行、打开目录、复制路径等）
    pub secondary_actions: Vec<SecondaryAction>,
}

impl SearchResult {
    /// 获取供 Ctrl+Shift+Enter 执行的管理员动作（若存在）
    pub fn admin_action(&self) -> Option<ResultAction> {
        match &self.primary_action {
            ResultAction::Launch {
                target,
                args,
                working_dir,
                ..
            } => Some(ResultAction::Launch {
                target: target.clone(),
                args: args.clone(),
                working_dir: working_dir.clone(),
                as_admin: true,
            }),
            ResultAction::RunShell { command, .. } => Some(ResultAction::RunShell {
                command: command.clone(),
                as_admin: true,
            }),
            _ => None,
        }
    }

    /// 获取供 Ctrl+O 打开所在目录的动作（若存在）
    pub fn reveal_action(&self) -> Option<ResultAction> {
        for sec in &self.secondary_actions {
            if matches!(sec.action, ResultAction::RevealInExplorer { .. }) {
                return Some(sec.action.clone());
            }
        }
        None
    }

    /// 获取供 Ctrl+C 复制的文本（优先复制算式结果/路径）
    pub fn copy_text(&self) -> String {
        for sec in &self.secondary_actions {
            if let ResultAction::CopyText { text } = &sec.action {
                return text.clone();
            }
        }
        if let ResultAction::CopyText { text } = &self.primary_action {
            return text.clone();
        }
        if let ResultAction::Launch { target, .. } = &self.primary_action {
            return target.clone();
        }
        self.title.clone()
    }
}
