use crate::core::pinyin::PinyinIndex;
use serde::{Deserialize, Serialize};

/// 应用来源分类
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum AppSource {
    StartMenu,
    Desktop,
    Uwp,
    AppPaths,
    ScoopOrWinget,
    PortableCustomDir,
    PortableEverything,
}

impl AppSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::StartMenu => "应用",
            Self::Desktop => "桌面快捷方式",
            Self::Uwp => "UWP 应用",
            Self::AppPaths => "系统注册应用",
            Self::ScoopOrWinget => "便携包应用",
            Self::PortableCustomDir => "绿色软件",
            Self::PortableEverything => "绿色软件 (Everything)",
        }
    }

    pub fn is_portable(self) -> bool {
        matches!(
            self,
            Self::PortableCustomDir | Self::PortableEverything | Self::ScoopOrWinget
        )
    }
}

/// 可持久化到 index_cache.json 的精简应用条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    /// 展示名称（优先取快捷方式名或 PE ProductName/FileDescription）
    pub name: String,
    /// 可执行文件/快捷方式目标路径
    pub target_path: String,
    /// 原始 .lnk 路径（若来自快捷方式）
    pub lnk_path: Option<String>,
    /// 启动参数
    pub args: Option<String>,
    /// 工作目录
    pub working_dir: Option<String>,
    /// UWP / MSIX 应用的 AppUserModelID
    pub uwp_aumid: Option<String>,
    /// PE 元数据描述或副标题
    pub description: String,
    /// 附加检索别名（exe 文件名、目录名、PE 英文/中文名等）
    pub aliases: Vec<String>,
    /// 来源类型
    pub source: AppSource,
    /// 基础权重（开始菜单/同名绿色主程序更高）
    pub base_priority: i32,
}

/// 内存态检索条目（附带预编译多音字拼音索引）
#[derive(Debug)]
pub struct IndexedApp {
    pub entry: AppEntry,
    pub name_index: PinyinIndex,
    pub alias_indices: Vec<PinyinIndex>,
    pub desc_index: Option<PinyinIndex>,
}

impl IndexedApp {
    pub fn from_entry(entry: AppEntry) -> Self {
        let name_index = PinyinIndex::new(&entry.name);
        let alias_indices = entry.aliases.iter().map(|a| PinyinIndex::new(a)).collect();
        let desc_index = if entry.description.is_empty()
            || entry.description.eq_ignore_ascii_case(&entry.name)
        {
            None
        } else {
            Some(PinyinIndex::new(&entry.description))
        };
        Self {
            entry,
            name_index,
            alias_indices,
            desc_index,
        }
    }
}
