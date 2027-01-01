use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.manifest");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let manifest_path = manifest_dir.join("assets").join("app.manifest");

    if target_env == "msvc" {
        // MSVC 目标直接通过链接器嵌入清单，无需外部 rc.exe
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
    } else if target_env == "gnu" {
        // GNU 目标若存在 windres，则编译 24 号 RT_MANIFEST 资源以启用 ComCtl32 v6 与 DPI 清单
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let rc_path = out_dir.join("rustrun_manifest.rc");
        let res_path = out_dir.join("rustrun_manifest.o");
        let escaped = manifest_path.to_string_lossy().replace('\\', "/");
        if fs::write(&rc_path, format!("1 24 \"{}\"\n", escaped)).is_ok() {
            if let Ok(status) = Command::new("windres")
                .args([
                    "-i",
                    &rc_path.to_string_lossy(),
                    "-o",
                    &res_path.to_string_lossy(),
                    "-O",
                    "coff",
                ])
                .status()
            {
                if status.success() {
                    println!("cargo:rustc-link-arg-bins={}", res_path.display());
                }
            }
        }
    }
}
