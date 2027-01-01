use crate::core::model::{ResultAction, SystemCommandKind};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{GlobalFree, HANDLE, HWND, LPARAM, WPARAM},
        System::{
            DataExchange::*, Memory::*, Power::SetSuspendState, ProcessStatus::EmptyWorkingSet,
            Shutdown::*, Threading::*,
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

fn wide(s: &str) -> Result<Vec<u16>, String> {
    if s.contains('\0') {
        return Err("文本包含空字符".into());
    }
    Ok(s.encode_utf16().chain([0]).collect())
}

fn launch(target: &str, args: Option<&str>, dir: Option<&str>, admin: bool) -> Result<(), String> {
    let verb = if admin { w!("runas") } else { w!("open") };
    let file = wide(target)?;
    let args = args.map(wide).transpose()?;
    let dir = dir.map(wide).transpose()?;
    let ptr = |v: &Option<Vec<u16>>| v.as_ref().map_or(PCWSTR::null(), |s| PCWSTR(s.as_ptr()));
    let code = unsafe {
        ShellExecuteW(
            None,
            verb,
            PCWSTR(file.as_ptr()),
            ptr(&args),
            ptr(&dir),
            SW_SHOWNORMAL,
        )
    }
    .0 as isize;
    if code <= 32 {
        return Err(format!("无法打开 {target}，Shell 错误码 {code}"));
    }
    Ok(())
}

fn activate(hwnd: HWND) -> Result<(), String> {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err("目标窗口已失效".into());
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(hwnd).as_bool() {
            return Ok(());
        }
        // 仅在普通切换失败后临时共享前台线程的输入队列。
        let tid = GetCurrentThreadId();
        let fg = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let attached = fg != 0 && fg != tid && AttachThreadInput(tid, fg, true).as_bool();
        let success = SetForegroundWindow(hwnd).as_bool();
        if attached {
            let _ = AttachThreadInput(tid, fg, false);
        }
        if !success && GetForegroundWindow() != hwnd {
            return Err("系统拒绝切换前台窗口".into());
        }
        Ok(())
    }
}

fn system_command(kind: SystemCommandKind) -> Result<(), String> {
    use SystemCommandKind::*;
    match kind {
        Lock => unsafe { LockWorkStation() }.map_err(|e| format!("锁屏失败：{e}")),
        Sleep | Hibernate => {
            if unsafe { SetSuspendState(u8::from(kind == Hibernate), 0, 0) } != 0 {
                Ok(())
            } else {
                Err(format!(
                    "切换电源状态失败：{}",
                    std::io::Error::last_os_error()
                ))
            }
        }
        Shutdown => launch("shutdown.exe", Some("/s /t 0"), None, false),
        Restart => launch("shutdown.exe", Some("/r /t 0"), None, false),
        SignOut => unsafe { ExitWindowsEx(EWX_LOGOFF, Default::default()) }
            .map_err(|e| format!("注销失败：{e}")),
        EmptyRecycleBin => {
            unsafe { SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI) }
                .map_err(|e| format!("清空回收站失败：{e}"))
        }
        RestartExplorer => {
            use std::os::windows::process::CommandExt;
            // 只终止当前桌面外壳所属的进程，避免波及其他用户会话。
            let shell = unsafe { GetShellWindow() };
            if !shell.is_invalid() {
                let mut pid = 0;
                unsafe {
                    GetWindowThreadProcessId(shell, Some(&mut pid));
                }
                if pid == 0 {
                    return Err("无法获取资源管理器进程".into());
                }
                let status = std::process::Command::new("taskkill.exe")
                    .args([
                        "/F",
                        "/PID",
                        &pid.to_string(),
                        "/FI",
                        "IMAGENAME eq explorer.exe",
                    ])
                    .creation_flags(CREATE_NO_WINDOW.0)
                    .status()
                    .map_err(|e| format!("无法执行 taskkill：{e}"))?;
                if !status.success() {
                    return Err("终止资源管理器失败".into());
                }
            }
            launch("explorer.exe", None, None, false)
        }
    }
}

pub fn execute_action(action: &ResultAction) -> Result<(), String> {
    use ResultAction::*;
    match action {
        Launch {
            target,
            args,
            working_dir,
            as_admin,
        } => launch(target, args.as_deref(), working_dir.as_deref(), *as_admin),
        LaunchUwp { aumid } => launch(
            "explorer.exe",
            Some(&format!(r"shell:AppsFolder\{aumid}")),
            None,
            false,
        ),
        RevealInExplorer { path } => launch(
            "explorer.exe",
            Some(&format!("/select,\"{}\"", path.display())),
            None,
            false,
        ),
        CopyText { text } => copy_to_clipboard(text),
        OpenUrl { url } | OpenSettingsUri { uri: url } => launch(url, None, None, false),
        RunShell { command, as_admin } => {
            let shell = if std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).any(|dir| dir.join("pwsh.exe").is_file()))
                .unwrap_or(false)
            {
                "pwsh.exe"
            } else {
                "powershell.exe"
            };
            launch(
                shell,
                Some(&format!("-NoExit -Command {command}")),
                None,
                *as_admin,
            )
        }
        ActivateWindow { hwnd } => activate(HWND(*hwnd as _)),
        CloseWindow { hwnd } => unsafe {
            let window = HWND(*hwnd as _);
            if !IsWindow(Some(window)).as_bool() {
                return Err("目标窗口已失效".into());
            }
            PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0))
                .map_err(|e| format!("关闭窗口失败：{e}"))
        },
        SystemCommand { kind } => system_command(*kind),
        SetQueryText { .. } | Noop => Ok(()),
    }
}

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    // CF_UNICODETEXT 位于未启用的 Ole 模块，其固定编号为 13。
    const CF_UNICODETEXT: u32 = 13;
    let data = wide(text)?;
    unsafe {
        // 消息窗口充当剪贴板所有者，使后台线程也可复制文本。
        let owner = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            None,
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
        .map_err(|e| format!("创建剪贴板窗口失败：{e}"))?;
        let result = (|| -> windows::core::Result<()> {
            let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2)?;
            let ptr = GlobalLock(mem).cast::<u16>();
            if ptr.is_null() {
                let err = windows::core::Error::from_thread();
                let _ = GlobalFree(Some(mem));
                return Err(err);
            }
            ptr.copy_from_nonoverlapping(data.as_ptr(), data.len());
            let _ = GlobalUnlock(mem);
            let write = OpenClipboard(Some(owner)).and_then(|_| {
                let transfer = EmptyClipboard()
                    .and_then(|_| SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))));
                let _ = CloseClipboard();
                transfer
            });
            // 仅在 SetClipboardData 成功后将内存所有权交给系统。
            if write.is_err() {
                let _ = GlobalFree(Some(mem));
            }
            write.map(|_| ())
        })();
        let _ = DestroyWindow(owner);
        result.map_err(|e| format!("写入剪贴板失败：{e}"))
    }
}

pub fn trim_working_set() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}
