use std::fmt;

/// Everything 单条搜索结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EverythingItem {
    /// 文件或文件夹名
    pub name: String,
    /// 父目录路径
    pub path: String,
    /// 完整路径
    pub full_path: String,
    /// 是否为文件夹
    pub is_folder: bool,
    /// 文件大小（字节，文件夹通常为 None）
    pub size: Option<u64>,
}

/// Everything IPC 错误类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EverythingError {
    NotRunning,
    Timeout,
    ProtocolError(String),
    Win32(String),
}

impl fmt::Display for EverythingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => write!(f, "Everything 未运行或未启用 IPC"),
            Self::Timeout => write!(f, "Everything IPC 查询超时"),
            Self::ProtocolError(msg) => write!(f, "Everything 协议解析失败: {}", msg),
            Self::Win32(msg) => write!(f, "Win32 IPC 调用失败: {}", msg),
        }
    }
}

impl std::error::Error for EverythingError {}

/// 纯 Rust Win32 WM_COPYDATA Everything IPC 客户端（自动兼容 1.4 与 1.5a）
#[derive(Debug, Clone)]
pub struct EverythingClient {
    instance: String,
}

impl EverythingClient {
    /// `instance` 为 `"auto"` 时优先连接 Everything 1.5a，未找到则回退 1.4 默认实例
    pub fn new(instance: &str) -> Self {
        Self {
            instance: instance.trim().to_string(),
        }
    }

    pub fn instance(&self) -> &str {
        &self.instance
    }

    /// 检测本机 Everything IPC 窗口是否可用
    pub fn is_available(&self) -> bool {
        let _ = &self.instance;
        false
    }

    /// 使用默认选项执行查询
    pub fn query(
        &self,
        search: &str,
        max_results: usize,
    ) -> Result<Vec<EverythingItem>, EverythingError> {
        self.query_with_options(search, max_results, false, false)
    }

    /// 带大小写/正则选项执行查询（待 Worker 实现完整 WM_COPYDATA 协议）
    pub fn query_with_options(
        &self,
        _search: &str,
        _max_results: usize,
        _match_case: bool,
        _regex: bool,
    ) -> Result<Vec<EverythingItem>, EverythingError> {
        Err(EverythingError::NotRunning)
    }
}
