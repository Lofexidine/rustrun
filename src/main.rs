#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod config;
pub mod core;
pub mod everything;
pub mod indexer;
pub mod platform;
pub mod plugins;
pub mod ui;
pub mod version;

use windows::{
    core::{w, HSTRING},
    Win32::{
        Foundation::*,
        System::{Com::*, Threading::CreateMutexW},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let run = || -> Result<(), String> {
            let mutex = CreateMutexW(None, false, w!("Global\\RustRun_SingleInstance_Mutex"))
                .map_err(|e| e.to_string())?;
            let result = if GetLastError() == ERROR_ALREADY_EXISTS {
                Ok(())
            } else {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                    .ok()
                    .map_err(|e| e.to_string())
                    .and_then(|_| {
                        let paths = config::AppPaths::resolve();
                        let cfg = config::AppConfig::load_or_create(&paths);
                        let r = ui::launcher_window::run_app(cfg, paths);
                        CoUninitialize();
                        r
                    })
            };
            let _ = CloseHandle(mutex);
            result
        };
        if let Err(e) = run() {
            MessageBoxW(None, &HSTRING::from(e), w!("RustRun"), MB_ICONERROR);
        }
    }
}
