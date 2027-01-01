use std::fmt;

#[cfg(windows)]
use std::cell::RefCell;
#[cfg(windows)]
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{
    GetLastError, ERROR_TIMEOUT, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::HBRUSH;
#[cfg(windows)]
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
#[cfg(windows)]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, HCURSOR, HICON,
    HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW, RegisterClassExW, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, TranslateMessage, UnregisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WNDCLASSEXW, WNDCLASS_STYLES, WM_COPYDATA,
};

/// Everything IPC Query2 的 COPYDATASTRUCT.dwData 标识
const EVERYTHING_IPC_COPYDATA_QUERY2W: usize = 18;

/// Query2 search_flags
const SEARCH_MATCHCASE: u32 = 0x1;
const SEARCH_REGEX: u32 = 0x8;

/// Query2 request_flags
const REQUEST_NAME: u32 = 0x1;
const REQUEST_PATH: u32 = 0x2;
const REQUEST_SIZE: u32 = 0x10;

/// Everything 默认按修改时间倒序排列
const SORT_DATE_MODIFIED_DESCENDING: u32 = 14;

/// EVERYTHING_IPC_ITEM2.flags：文件夹标记
const ITEM_FLAG_FOLDER: u32 = 0x1;

/// Query2 头部固定 7 个 u32（小端）
const QUERY2_HEADER_SIZE: usize = 28;
/// List2 头部固定 5 个 u32
const LIST2_HEADER_SIZE: usize = 20;
/// EVERYTHING_IPC_ITEM2 固定 8 字节
const LIST2_ITEM_SIZE: usize = 8;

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
        #[cfg(windows)]
        {
            self.find_everything_window().is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// 使用默认选项执行查询
    pub fn query(
        &self,
        search: &str,
        max_results: usize,
    ) -> Result<Vec<EverythingItem>, EverythingError> {
        self.query_with_options(search, max_results, false, false)
    }

    /// 带大小写/正则选项执行查询
    pub fn query_with_options(
        &self,
        search: &str,
        max_results: usize,
        match_case: bool,
        regex: bool,
    ) -> Result<Vec<EverythingItem>, EverythingError> {
        #[cfg(windows)]
        {
            self.query_windows(search, max_results, match_case, regex)
        }
        #[cfg(not(windows))]
        {
            let _ = (search, max_results, match_case, regex);
            Err(EverythingError::NotRunning)
        }
    }

    #[cfg(windows)]
    fn find_everything_window(&self) -> Option<HWND> {
        let instance = self.instance.trim();

        if instance.is_empty() || instance.eq_ignore_ascii_case("auto") {
            // 优先 Everything 1.5a，未找到则回退 1.4 默认实例
            return find_window_by_class("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)")
                .or_else(|| find_window_by_class("EVERYTHING_TASKBAR_NOTIFICATION"));
        }

        if instance.to_ascii_uppercase().starts_with("EVERYTHING_") {
            find_window_by_class(instance)
        } else {
            find_window_by_class(&format!("EVERYTHING_TASKBAR_NOTIFICATION_({})", instance))
        }
    }

    #[cfg(windows)]
    fn query_windows(
        &self,
        search: &str,
        max_results: usize,
        match_case: bool,
        regex: bool,
    ) -> Result<Vec<EverythingItem>, EverythingError> {
        if max_results == 0 {
            return Ok(Vec::new());
        }

        let Some(target) = self.find_everything_window() else {
            return Err(EverythingError::NotRunning);
        };

        let hidden = HiddenWindow::create()?;
        let reply_hwnd_u32 = (hidden.hwnd.0 as usize) as u32;
        let reply_id = NEXT_REPLY_ID.fetch_add(1, Ordering::Relaxed);

        let mut search_flags = 0u32;
        if match_case {
            search_flags |= SEARCH_MATCHCASE;
        }
        if regex {
            search_flags |= SEARCH_REGEX;
        }

        let max_results_u32 = if max_results > u32::MAX as usize {
            u32::MAX
        } else {
            max_results as u32
        };
        let request_flags = REQUEST_NAME | REQUEST_PATH | REQUEST_SIZE;

        let query_buf = encode_query2(
            reply_hwnd_u32,
            reply_id,
            search_flags,
            0,
            max_results_u32,
            request_flags,
            SORT_DATE_MODIFIED_DESCENDING,
            search,
        );
        let cb_data = u32::try_from(query_buf.len())
            .map_err(|_| EverythingError::ProtocolError("查询请求过大".to_string()))?;

        // 必须在发送前准备好 TLS 状态，以接收 Everything 可能在 SendMessageTimeout 内同步回包
        let _reply_guard = ReplyGuard::arm(reply_id);

        let cds = COPYDATASTRUCT {
            dwData: EVERYTHING_IPC_COPYDATA_QUERY2W,
            cbData: cb_data,
            lpData: query_buf.as_ptr() as *mut core::ffi::c_void,
        };

        let mut send_result: usize = 0;
        let ret = unsafe {
            SendMessageTimeoutW(
                target,
                WM_COPYDATA,
                WPARAM(hidden.hwnd.0 as usize),
                LPARAM(&cds as *const COPYDATASTRUCT as isize),
                SMTO_ABORTIFHUNG,
                500,
                Some(&mut send_result as *mut usize),
            )
        };

        if ret.0 == 0 {
            let last_error = unsafe { GetLastError() };
            if last_error.0 == ERROR_TIMEOUT.0 {
                return Err(EverythingError::Timeout);
            }
            // 部分 Everything 版本可能返回 0 但已通过异步方式回包；仅在确无回包且存在系统错误时报错
            if last_error.0 != 0 && !ReplyGuard::has_payload() {
                return Err(EverythingError::Win32(format!(
                    "SendMessageTimeoutW 失败: Win32 错误 {}",
                    last_error.0
                )));
            }
        }

        if let Some(payload) = ReplyGuard::take_payload() {
            return decode_list2(&payload);
        }

        // Everything 异步回复：短时消息泵等待回包，最多 500ms
        let deadline = Instant::now() + Duration::from_millis(500);
        let mut msg = MSG::default();

        loop {
            if let Some(payload) = ReplyGuard::take_payload() {
                return decode_list2(&payload);
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(EverythingError::Timeout);
            }

            let peeked = unsafe {
                PeekMessageW(&mut msg, Some(hidden.hwnd), 0, 0, PM_REMOVE).0 != 0
            };
            if peeked {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    let _ = DispatchMessageW(&msg);
                }
                continue;
            }

            let remaining = deadline.saturating_duration_since(Instant::now());
            let sleep_for = remaining.min(Duration::from_millis(2));
            if !sleep_for.is_zero() {
                std::thread::sleep(sleep_for);
            }
        }
    }
}

/// 将 Query2 请求编码为 `EVERYTHING_IPC_QUERY2` 字节流（小端序）
fn encode_query2(
    reply_hwnd: u32,
    reply_copydata_message: u32,
    search_flags: u32,
    offset: u32,
    max_results: u32,
    request_flags: u32,
    sort_type: u32,
    search: &str,
) -> Vec<u8> {
    let units: Vec<u16> = search.encode_utf16().collect();
    let mut out = Vec::with_capacity(QUERY2_HEADER_SIZE + (units.len() + 1) * 2);

    for field in [
        reply_hwnd,
        reply_copydata_message,
        search_flags,
        offset,
        max_results,
        request_flags,
        sort_type,
    ] {
        out.extend_from_slice(&field.to_le_bytes());
    }

    for unit in units {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// 解析 `EVERYTHING_IPC_LIST2` 字节流；任何截断/越界/畸形数据均返回 `ProtocolError`
fn decode_list2(data: &[u8]) -> Result<Vec<EverythingItem>, EverythingError> {
    let _totitems = read_u32_le(data, 0)?;
    let numitems = read_u32_le(data, 4)?;
    let _offset = read_u32_le(data, 8)?;
    let request_flags = read_u32_le(data, 12)?;
    let _sort_type = read_u32_le(data, 16)?;

    let numitems_usize = numitems as usize;
    let items_bytes = numitems_usize
        .checked_mul(LIST2_ITEM_SIZE)
        .ok_or_else(|| protocol_error("numitems 过大导致表长度溢出"))?;
    let items_end = LIST2_HEADER_SIZE
        .checked_add(items_bytes)
        .ok_or_else(|| protocol_error("List2 项目表偏移溢出"))?;
    if items_end > data.len() {
        return Err(protocol_error(format!(
            "List2 项目表被截断：需要 {} 字节，实际 {} 字节",
            items_end,
            data.len()
        )));
    }

    let mut items = Vec::with_capacity(numitems_usize);
    for index in 0..numitems_usize {
        let item_pos = LIST2_HEADER_SIZE + index * LIST2_ITEM_SIZE;
        let flags = read_u32_le(data, item_pos)?;
        let data_offset = read_u32_le(data, item_pos + 4)? as usize;
        let is_folder = (flags & ITEM_FLAG_FOLDER) != 0;

        let mut cursor = data_offset;

        let name = if (request_flags & REQUEST_NAME) != 0 {
            let (value, next) = read_utf16_string(data, cursor)?;
            cursor = next;
            value
        } else {
            String::new()
        };

        let path = if (request_flags & REQUEST_PATH) != 0 {
            let (value, next) = read_utf16_string(data, cursor)?;
            cursor = next;
            value
        } else {
            String::new()
        };

        let size = if (request_flags & REQUEST_SIZE) != 0 {
            let raw = read_i64_le(data, cursor)?;
            if raw < 0 {
                None
            } else {
                Some(raw as u64)
            }
        } else {
            None
        };

        let full_path = compose_full_path(&path, &name);
        items.push(EverythingItem {
            name,
            path,
            full_path,
            is_folder,
            size,
        });
    }

    Ok(items)
}

fn protocol_error(message: impl Into<String>) -> EverythingError {
    EverythingError::ProtocolError(message.into())
}

fn checked_range(
    data: &[u8],
    offset: usize,
    len: usize,
    what: &str,
) -> Result<std::ops::Range<usize>, EverythingError> {
    let end = offset
        .checked_add(len)
        .ok_or_else(|| protocol_error(format!("{} 偏移溢出", what)))?;
    if end > data.len() {
        return Err(protocol_error(format!(
            "{} 越界：offset={} len={} 缓冲区长度={}",
            what,
            offset,
            len,
            data.len()
        )));
    }
    Ok(offset..end)
}

fn read_u32_le(data: &[u8], offset: usize) -> Result<u32, EverythingError> {
    let range = checked_range(data, offset, 4, "u32")?;
    let arr: [u8; 4] = data
        .get(range)
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| protocol_error("u32 读取失败"))?;
    Ok(u32::from_le_bytes(arr))
}

fn read_i64_le(data: &[u8], offset: usize) -> Result<i64, EverythingError> {
    let range = checked_range(data, offset, 8, "i64")?;
    let arr: [u8; 8] = data
        .get(range)
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| protocol_error("i64 读取失败"))?;
    Ok(i64::from_le_bytes(arr))
}

fn read_utf16_string(data: &[u8], offset: usize) -> Result<(String, usize), EverythingError> {
    let char_len_u32 = read_u32_le(data, offset)?;
    let char_len = char_len_u32 as usize;
    let start = offset
        .checked_add(4)
        .ok_or_else(|| protocol_error("字符串长度字段偏移溢出"))?;

    let payload_len = char_len
        .checked_mul(2)
        .ok_or_else(|| protocol_error("字符串字节长度溢出"))?;
    let with_nul_len = char_len
        .checked_add(1)
        .and_then(|n| n.checked_mul(2))
        .ok_or_else(|| protocol_error("字符串含 NUL 长度溢出"))?;
    let end = start
        .checked_add(with_nul_len)
        .ok_or_else(|| protocol_error("字符串末尾偏移溢出"))?;
    if end > data.len() {
        return Err(protocol_error(format!(
            "UTF-16LE 字符串越界：offset={} chars={} 缓冲区长度={}",
            offset,
            char_len,
            data.len()
        )));
    }

    let slice = data
        .get(start..end)
        .ok_or_else(|| protocol_error("UTF-16LE 字符串切片越界"))?;
    let text_slice = slice
        .get(..payload_len)
        .ok_or_else(|| protocol_error("UTF-16LE 字符串载荷越界"))?;

    let mut units = Vec::with_capacity(char_len);
    for chunk in text_slice.chunks_exact(2) {
        let pair = [chunk[0], chunk[1]];
        units.push(u16::from_le_bytes(pair));
    }

    let value = String::from_utf16(&units)
        .map_err(|_| protocol_error("UTF-16LE 字符串包含非法代理项"))?;
    Ok((value, end))
}

fn compose_full_path(path: &str, name: &str) -> String {
    if path.is_empty() {
        return name.to_string();
    }
    if name.is_empty() {
        return path.to_string();
    }

    let mut full = String::with_capacity(path.len() + name.len() + 1);
    full.push_str(path);
    if !full.ends_with('\\') && !full.ends_with('/') {
        full.push('\\');
    }
    full.push_str(name);
    full
}

#[cfg(windows)]
static NEXT_REPLY_ID: AtomicU32 = AtomicU32::new(0x5252_0001);
#[cfg(windows)]
static NEXT_CLASS_SEQ: AtomicUsize = AtomicUsize::new(1);

#[cfg(windows)]
struct ReplyState {
    expected_id: Option<u32>,
    payload: Option<Vec<u8>>,
}

#[cfg(windows)]
thread_local! {
    static REPLY_STATE: RefCell<ReplyState> = RefCell::new(ReplyState {
        expected_id: None,
        payload: None,
    });
}

#[cfg(windows)]
struct ReplyGuard;

#[cfg(windows)]
impl ReplyGuard {
    fn arm(reply_id: u32) -> Self {
        REPLY_STATE.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.expected_id = Some(reply_id);
                state.payload = None;
            }
        });
        Self
    }

    fn has_payload() -> bool {
        REPLY_STATE.with(|cell| {
            cell.try_borrow()
                .map(|state| state.payload.is_some())
                .unwrap_or(false)
        })
    }

    fn take_payload() -> Option<Vec<u8>> {
        REPLY_STATE.with(|cell| {
            cell.try_borrow_mut()
                .ok()
                .and_then(|mut state| state.payload.take())
        })
    }
}

#[cfg(windows)]
impl Drop for ReplyGuard {
    fn drop(&mut self) {
        REPLY_STATE.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.expected_id = None;
                state.payload = None;
            }
        });
    }
}

#[cfg(windows)]
unsafe extern "system" fn reply_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_COPYDATA {
        if lparam.0 == 0 {
            return LRESULT(0);
        }

        let cds = &*(lparam.0 as *const COPYDATASTRUCT);
        let expected = REPLY_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|state| state.expected_id)
        });

        let Some(expected) = expected else {
            return LRESULT(0);
        };
        if cds.dwData != expected as usize {
            return LRESULT(0);
        }

        let len = cds.cbData as usize;
        let bytes = if len == 0 {
            Some(Vec::new())
        } else if cds.lpData.is_null() {
            None
        } else {
            Some(std::slice::from_raw_parts(cds.lpData as *const u8, len).to_vec())
        };

        let Some(bytes) = bytes else {
            return LRESULT(0);
        };

        let stored = REPLY_STATE.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.payload = Some(bytes);
                true
            } else {
                false
            }
        });

        return if stored { LRESULT(1) } else { LRESULT(0) };
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
struct HiddenWindow {
    hwnd: HWND,
    hinstance: HINSTANCE,
    class_name: Vec<u16>,
}

#[cfg(windows)]
impl HiddenWindow {
    fn create() -> Result<Self, EverythingError> {
        unsafe {
            let module = GetModuleHandleW(PCWSTR::null()).map_err(|err| {
                EverythingError::Win32(format!("GetModuleHandleW 失败: {}", err))
            })?;
            let hinstance = HINSTANCE(module.0);

            let seq = NEXT_CLASS_SEQ.fetch_add(1, Ordering::Relaxed);
            let class_name_str = format!("RustRunEverythingIpcReply_{}_{}", std::process::id(), seq);
            let class_name = wide_nul(&class_name_str);

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: WNDCLASS_STYLES(0),
                lpfnWndProc: Some(reply_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: HICON::default(),
                hCursor: HCURSOR::default(),
                hbrBackground: HBRUSH::default(),
                lpszMenuName: PCWSTR::null(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                hIconSm: HICON::default(),
            };

            if RegisterClassExW(&wc) == 0 {
                let last_error = GetLastError();
                return Err(EverythingError::Win32(format!(
                    "RegisterClassExW 失败: Win32 错误 {}",
                    last_error.0
                )));
            }

            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(hinstance),
                None,
            ) {
                Ok(hwnd) => hwnd,
                Err(err) => {
                    let _ = UnregisterClassW(PCWSTR(class_name.as_ptr()), Some(hinstance));
                    return Err(EverythingError::Win32(format!(
                        "CreateWindowExW 失败: {}",
                        err
                    )));
                }
            };

            Ok(Self {
                hwnd,
                hinstance,
                class_name,
            })
        }
    }
}

#[cfg(windows)]
impl Drop for HiddenWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(PCWSTR(self.class_name.as_ptr()), Some(self.hinstance));
        }
    }
}

#[cfg(windows)]
fn wide_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn find_window_by_class(class_name: &str) -> Option<HWND> {
    let class_wide = wide_nul(class_name);
    unsafe {
        FindWindowW(PCWSTR(class_wide.as_ptr()), PCWSTR::null())
            .ok()
            .filter(|hwnd| !hwnd.is_invalid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_u32(buf: &mut Vec<u8>, value: u32) {
        buf.extend_from_slice(&value.to_le_bytes());
    }

    fn push_utf16_string(buf: &mut Vec<u8>, text: &str) {
        let units: Vec<u16> = text.encode_utf16().collect();
        push_u32(buf, units.len() as u32);
        for unit in units {
            buf.extend_from_slice(&unit.to_le_bytes());
        }
        buf.extend_from_slice(&0u16.to_le_bytes());
    }

    /// 测试用 List2 构造器：items 为 (是否文件夹, 名称, 父路径, 大小)
    fn build_list2(request_flags: u32, items: &[(bool, &str, &str, i64)]) -> Vec<u8> {
        let mut payloads: Vec<Vec<u8>> = Vec::with_capacity(items.len());
        for (_, name, path, size) in items {
            let mut payload = Vec::new();
            if (request_flags & REQUEST_NAME) != 0 {
                push_utf16_string(&mut payload, name);
            }
            if (request_flags & REQUEST_PATH) != 0 {
                push_utf16_string(&mut payload, path);
            }
            if (request_flags & REQUEST_SIZE) != 0 {
                payload.extend_from_slice(&size.to_le_bytes());
            }
            payloads.push(payload);
        }

        let header_and_items = LIST2_HEADER_SIZE + items.len() * LIST2_ITEM_SIZE;
        let mut data = Vec::new();
        push_u32(&mut data, items.len() as u32);
        push_u32(&mut data, items.len() as u32);
        push_u32(&mut data, 0);
        push_u32(&mut data, request_flags);
        push_u32(&mut data, SORT_DATE_MODIFIED_DESCENDING);

        let mut offset = header_and_items;
        for ((is_folder, _, _, _), payload) in items.iter().zip(payloads.iter()) {
            push_u32(&mut data, if *is_folder { ITEM_FLAG_FOLDER } else { 0 });
            push_u32(&mut data, offset as u32);
            offset += payload.len();
        }
        for payload in payloads {
            data.extend_from_slice(&payload);
        }
        data
    }

    #[test]
    fn encodes_query2_header_and_utf16le_search() {
        let search = "报告";
        let bytes = encode_query2(
            0x1234_5678,
            0x5252_0001,
            SEARCH_MATCHCASE | SEARCH_REGEX,
            0,
            250,
            REQUEST_NAME | REQUEST_PATH | REQUEST_SIZE,
            SORT_DATE_MODIFIED_DESCENDING,
            search,
        );

        assert_eq!(bytes.len(), QUERY2_HEADER_SIZE + (2 + 1) * 2);
        assert_eq!(&bytes[0..4], &0x1234_5678u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &0x5252_0001u32.to_le_bytes());
        assert_eq!(&bytes[8..12], &(SEARCH_MATCHCASE | SEARCH_REGEX).to_le_bytes());
        assert_eq!(&bytes[12..16], &0u32.to_le_bytes());
        assert_eq!(&bytes[16..20], &250u32.to_le_bytes());
        assert_eq!(
            &bytes[20..24],
            &(REQUEST_NAME | REQUEST_PATH | REQUEST_SIZE).to_le_bytes()
        );
        assert_eq!(&bytes[24..28], &SORT_DATE_MODIFIED_DESCENDING.to_le_bytes());

        let expected_units: Vec<u16> = search
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut expected_tail = Vec::new();
        for unit in expected_units {
            expected_tail.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(&bytes[28..], expected_tail.as_slice());
    }

    #[test]
    fn decodes_list2_files_folders_roots_and_sizes() {
        let request_flags = REQUEST_NAME | REQUEST_PATH | REQUEST_SIZE;
        let data = build_list2(
            request_flags,
            &[
                (true, "Windows", r"C:\", -1),
                (false, "report.pdf", r"D:\Tools", 2048),
                (false, "空文件.txt", r"D:\Tools", 0),
            ],
        );

        let items = decode_list2(&data).expect("合法 List2 应解析成功");
        assert_eq!(items.len(), 3);

        assert_eq!(items[0].name, "Windows");
        assert_eq!(items[0].path, r"C:\");
        assert_eq!(items[0].full_path, r"C:\Windows");
        assert!(items[0].is_folder);
        assert_eq!(items[0].size, None);

        assert_eq!(items[1].name, "report.pdf");
        assert_eq!(items[1].path, r"D:\Tools");
        assert_eq!(items[1].full_path, r"D:\Tools\report.pdf");
        assert!(!items[1].is_folder);
        assert_eq!(items[1].size, Some(2048));

        assert_eq!(items[2].name, "空文件.txt");
        assert_eq!(items[2].path, r"D:\Tools");
        assert_eq!(items[2].full_path, r"D:\Tools\空文件.txt");
        assert!(!items[2].is_folder);
        assert_eq!(items[2].size, Some(0));
    }

    #[test]
    fn decodes_list2_without_size_request() {
        let request_flags = REQUEST_NAME | REQUEST_PATH;
        let data = build_list2(request_flags, &[(false, "a.txt", r"C:\", -1)]);
        let items = decode_list2(&data).expect("无 SIZE 字段也应解析成功");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].full_path, r"C:\a.txt");
        assert_eq!(items[0].size, None);
    }

    #[test]
    fn rejects_truncated_and_malformed_list2_without_panicking() {
        let request_flags = REQUEST_NAME | REQUEST_PATH | REQUEST_SIZE;
        let valid = build_list2(request_flags, &[(false, "report.pdf", r"D:\Tools", 2048)]);

        // 空缓冲区与短头部
        assert!(matches!(
            decode_list2(&[]),
            Err(EverythingError::ProtocolError(_))
        ));
        assert!(matches!(
            decode_list2(&[0u8; 19]),
            Err(EverythingError::ProtocolError(_))
        ));

        // 合法数据的任意前缀截断都必须报错而不是 panic
        for cut in [0usize, 4, 12, 19, 20, 27, 28, valid.len() - 1] {
            let res = decode_list2(&valid[..cut]);
            assert!(
                matches!(res, Err(EverythingError::ProtocolError(_))),
                "cut={} 应返回 ProtocolError",
                cut
            );
        }

        // 头部声明超大 numitems，但缺少对应项目表
        let mut bad_count = Vec::new();
        push_u32(&mut bad_count, 1);
        push_u32(&mut bad_count, u32::MAX);
        push_u32(&mut bad_count, 0);
        push_u32(&mut bad_count, request_flags);
        push_u32(&mut bad_count, SORT_DATE_MODIFIED_DESCENDING);
        assert!(matches!(
            decode_list2(&bad_count),
            Err(EverythingError::ProtocolError(_))
        ));

        // data_offset 越界
        let mut bad_offset = Vec::new();
        push_u32(&mut bad_offset, 1);
        push_u32(&mut bad_offset, 1);
        push_u32(&mut bad_offset, 0);
        push_u32(&mut bad_offset, request_flags);
        push_u32(&mut bad_offset, SORT_DATE_MODIFIED_DESCENDING);
        push_u32(&mut bad_offset, 0);
        push_u32(&mut bad_offset, u32::MAX);
        assert!(matches!(
            decode_list2(&bad_offset),
            Err(EverythingError::ProtocolError(_))
        ));

        // 字符串长度声明超出缓冲区
        let mut bad_string_len = Vec::new();
        push_u32(&mut bad_string_len, 1);
        push_u32(&mut bad_string_len, 1);
        push_u32(&mut bad_string_len, 0);
        push_u32(&mut bad_string_len, REQUEST_NAME);
        push_u32(&mut bad_string_len, SORT_DATE_MODIFIED_DESCENDING);
        push_u32(&mut bad_string_len, 0);
        push_u32(&mut bad_string_len, 28);
        push_u32(&mut bad_string_len, u32::MAX);
        assert!(matches!(
            decode_list2(&bad_string_len),
            Err(EverythingError::ProtocolError(_))
        ));

        // 缺少字符串末尾 NUL 单元
        let mut missing_nul = Vec::new();
        push_u32(&mut missing_nul, 1);
        push_u32(&mut missing_nul, 1);
        push_u32(&mut missing_nul, 0);
        push_u32(&mut missing_nul, REQUEST_NAME);
        push_u32(&mut missing_nul, SORT_DATE_MODIFIED_DESCENDING);
        push_u32(&mut missing_nul, 0);
        push_u32(&mut missing_nul, 28);
        push_u32(&mut missing_nul, 1);
        missing_nul.extend_from_slice(&('A' as u16).to_le_bytes());
        assert!(matches!(
            decode_list2(&missing_nul),
            Err(EverythingError::ProtocolError(_))
        ));

        // 非法 UTF-16 代理项
        let mut invalid_utf16 = Vec::new();
        push_u32(&mut invalid_utf16, 1);
        push_u32(&mut invalid_utf16, 1);
        push_u32(&mut invalid_utf16, 0);
        push_u32(&mut invalid_utf16, REQUEST_NAME);
        push_u32(&mut invalid_utf16, SORT_DATE_MODIFIED_DESCENDING);
        push_u32(&mut invalid_utf16, 0);
        push_u32(&mut invalid_utf16, 28);
        push_u32(&mut invalid_utf16, 1);
        invalid_utf16.extend_from_slice(&0xD800u16.to_le_bytes());
        invalid_utf16.extend_from_slice(&0u16.to_le_bytes());
        assert!(matches!(
            decode_list2(&invalid_utf16),
            Err(EverythingError::ProtocolError(_))
        ));
    }
}
