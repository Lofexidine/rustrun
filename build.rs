use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// RT_VERSION 资源类型
const RT_VERSION: u16 = 16;
/// 版本资源 ID
const VERSION_RESOURCE_ID: u16 = 1;
const LANG_EN_US: u16 = 0x0409;
const CODEPAGE_UNICODE: u16 = 0x04B0;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    for name in [
        "RUST_RUN_VERSION_OVERRIDE",
        "GITHUB_REF_TYPE",
        "GITHUB_REF_NAME",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    watch_git_refs(&manifest_dir);
    let version = resolve_version(&manifest_dir);
    // 供 Rust 代码通过 env!("RUST_RUN_VERSION") 读取
    println!("cargo:rustc-env=RUST_RUN_VERSION={}", version);

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let manifest_path = manifest_dir.join("assets").join("app.manifest");

    // 直接生成二进制 .res（不依赖 rc.exe），既可用于 MSVC，也可经 cvtres 转成 COFF 供 GNU ld 使用
    let res_path = out_dir.join("rustrun_version.res");
    let numbers = parse_version_numbers(&version);
    let version_blob = build_version_blob(&version, numbers);
    if let Err(err) = fs::write(&res_path, build_res_file(&version_blob)) {
        println!("cargo:warning=写入版本资源失败: {err}");
    }

    if target_env == "msvc" {
        // MSVC 目标直接通过链接器嵌入清单，无需外部 rc.exe
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
        if res_path.is_file() {
            // 优先转成 COFF 目标文件；若系统没有 cvtres，则把 .res 直接交给 link.exe
            if let Some(obj) = compile_res_to_coff(&res_path, &out_dir, &target_arch) {
                println!("cargo:rustc-link-arg-bins={}", obj.display());
            } else {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
        }
    } else if target_env == "gnu" {
        if res_path.is_file() {
            if let Some(obj) = compile_res_to_coff(&res_path, &out_dir, &target_arch) {
                println!("cargo:rustc-link-arg-bins={}", obj.display());
            } else {
                // 没有 cvtres 时退回 windres + .rc
                let rc_path = out_dir.join("rustrun_version.rc");
                if write_version_rc(&rc_path, &version, numbers).is_ok() {
                    if let Some(obj) = compile_rc_with_windres(&rc_path, &out_dir) {
                        println!("cargo:rustc-link-arg-bins={}", obj.display());
                    } else {
                        println!("cargo:warning=未找到 cvtres.exe 或 windres，exe 将不包含 VERSIONINFO 资源");
                    }
                }
            }
        }

        // 版本资源之外的清单资源：GNU 目标若存在 windres，则编译 24 号 RT_MANIFEST
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let rc_path = out_dir.join("rustrun_manifest.rc");
        let obj_path = out_dir.join("rustrun_manifest.o");
        let escaped = manifest_path.to_string_lossy().replace('\\', "/");
        if fs::write(&rc_path, format!("1 24 \"{}\"\n", escaped)).is_ok() {
            if let Ok(status) = Command::new("windres")
                .args([
                    "-i",
                    &rc_path.to_string_lossy(),
                    "-o",
                    &obj_path.to_string_lossy(),
                    "-O",
                    "coff",
                ])
                .status()
            {
                if status.success() {
                    println!("cargo:rustc-link-arg-bins={}", obj_path.display());
                }
            }
        }
    }
}

/// Track the actual Git paths (including linked worktrees). We deliberately omit
/// --dirty: changes to tracked source files no longer require a build-script rerun.
fn watch_git_refs(manifest_dir: &Path) {
    let head_ref = git_output(manifest_dir, &["symbolic-ref", "-q", "HEAD"]);
    let mut refs = vec!["HEAD", "packed-refs", "refs/tags"];
    if let Some(ref root) = head_ref {
        refs.push(root);
    }
    for name in refs {
        if let Some(path) = git_output(
            manifest_dir,
            &["rev-parse", "--path-format=absolute", "--git-path", name],
        ) {
            let path = PathBuf::from(path);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            } else if name != "packed-refs" {
                // A packed branch such as feat/name may lack intermediate directories.
                // Watch the nearest existing ancestor so creating a loose ref reruns us.
                if let Some(parent) = existing_ref_parent(&path) {
                    println!("cargo:rerun-if-changed={}", parent.display());
                }
            }
        }
    }
}

fn existing_ref_parent(path: &Path) -> Option<&Path> {
    path.ancestors().skip(1).find(|parent| parent.is_dir())
}

fn resolve_version(manifest_dir: &Path) -> String {
    let override_version = env::var("RUST_RUN_VERSION_OVERRIDE").ok();
    let ci_tag = if env::var("GITHUB_REF_TYPE").ok().as_deref() == Some("tag") {
        env::var("GITHUB_REF_NAME").ok()
    } else {
        None
    };
    let tag = git_output(manifest_dir, &["describe", "--tags", "--match", "v[0-9]*"]);
    let hash = git_output(manifest_dir, &["rev-parse", "--short", "HEAD"]);
    let version = choose_version(
        override_version.as_deref(),
        tag.as_deref(),
        ci_tag.as_deref(),
        hash.as_deref(),
        &package_version(),
    );
    assert!(
        !version.chars().any(char::is_control),
        "version must not contain control characters"
    );
    version
}

fn choose_version(
    override_version: Option<&str>,
    tag: Option<&str>,
    ci_tag: Option<&str>,
    hash: Option<&str>,
    package: &str,
) -> String {
    if let Some(value) = [override_version, tag, ci_tag]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|value| !value.is_empty())
    {
        return value.to_owned();
    }
    match hash {
        Some(hash) => format!("v{package}+git.{hash}"),
        None => format!("v{package}"),
    }
}

fn package_version() -> String {
    env::var("CARGO_PKG_VERSION")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "0.0.0".to_string())
}

fn git_output(manifest_dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(manifest_dir)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// 从 `v0.2.0`、`v0.2.0-dirty`、`v0.2.0-3-gabc1234` 中提取 4 段数字版本。
fn parse_version_numbers(version: &str) -> [u16; 4] {
    let core = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("");
    let mut numbers = [0u16; 4];
    for (idx, part) in core.split('.').take(4).enumerate() {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(value) = digits.parse::<u16>() {
            numbers[idx] = value;
        }
    }
    numbers
}

fn utf16z(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&[0, 0]);
    bytes
}

fn pad4(bytes: &mut Vec<u8>) {
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
}

/// 构造一个 VS_VERSIONINFO 风格的数据块（WCHAR 对齐到 DWORD）。
fn version_block(key: &str, w_type: u16, value_len: u16, value: &[u8], children: &[u8]) -> Vec<u8> {
    let mut block = Vec::new();
    block.extend_from_slice(&0u16.to_le_bytes()); // wLength 占位
    block.extend_from_slice(&value_len.to_le_bytes());
    block.extend_from_slice(&w_type.to_le_bytes());
    block.extend_from_slice(&utf16z(key));
    pad4(&mut block);
    block.extend_from_slice(value);
    block.extend_from_slice(children);
    pad4(&mut block);
    let length = block.len() as u16;
    block[..2].copy_from_slice(&length.to_le_bytes());
    block
}

fn string_block(name: &str, value: &str) -> Vec<u8> {
    let value_bytes = utf16z(value);
    version_block(name, 1, (value_bytes.len() / 2) as u16, &value_bytes, &[])
}

fn translation_block() -> Vec<u8> {
    let mut block = Vec::new();
    block.extend_from_slice(&0u16.to_le_bytes()); // wLength 占位
    block.extend_from_slice(&4u16.to_le_bytes()); // wValueLength
    block.extend_from_slice(&0u16.to_le_bytes()); // wType = binary
    block.extend_from_slice(&utf16z("Translation"));
    pad4(&mut block);
    block.extend_from_slice(&LANG_EN_US.to_le_bytes());
    block.extend_from_slice(&CODEPAGE_UNICODE.to_le_bytes());
    let length = block.len() as u16;
    block[..2].copy_from_slice(&length.to_le_bytes());
    block
}

fn build_version_blob(version: &str, numbers: [u16; 4]) -> Vec<u8> {
    let [major, minor, patch, build] = numbers;
    let version_ms = ((major as u32) << 16) | minor as u32;
    let version_ls = ((patch as u32) << 16) | build as u32;
    let fixed: [u32; 13] = [
        0xFEEF04BD,  // dwSignature
        0x0001_0000, // dwStrucVersion
        version_ms,  // dwFileVersionMS
        version_ls,  // dwFileVersionLS
        version_ms,  // dwProductVersionMS
        version_ls,  // dwProductVersionLS
        0x3F,        // dwFileFlagsMask
        0,           // dwFileFlags
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,           // dwFileSubtype
        0,           // dwFileDateMS
        0,           // dwFileDateLS
    ];
    let mut fixed_bytes = Vec::with_capacity(52);
    for word in fixed {
        fixed_bytes.extend_from_slice(&word.to_le_bytes());
    }

    let mut strings = Vec::new();
    for (name, value) in [
        ("CompanyName", "RustRun"),
        (
            "FileDescription",
            "RustRun - Low-memory Windows Quick Launcher",
        ),
        ("FileVersion", version),
        ("InternalName", "rustrun"),
        ("LegalCopyright", "MIT License"),
        ("OriginalFilename", "rustrun.exe"),
        ("ProductName", "RustRun"),
        ("ProductVersion", version),
    ] {
        strings.extend_from_slice(&string_block(name, value));
    }

    let string_table = version_block("040904b0", 1, 0, &[], &strings);
    let string_file_info = version_block("StringFileInfo", 1, 0, &[], &string_table);
    let translation = translation_block();
    let var_file_info = version_block("VarFileInfo", 1, 0, &[], &translation);
    let mut children = string_file_info;
    children.extend_from_slice(&var_file_info);

    // 根节点包含二进制 VS_FIXEDFILEINFO，wType 必须为 0
    version_block(
        "VS_VERSION_INFO",
        0,
        fixed_bytes.len() as u16,
        &fixed_bytes,
        &children,
    )
}

/// 生成 Windows `.res` 文件（32 字节文件头 + 单个 RT_VERSION 条目）。
fn build_res_file(version_blob: &[u8]) -> Vec<u8> {
    // WinResMagic: 0x00000000, 0x00000020, 0xFFFF0000, 0xFFFF0000（小端）
    const MAGIC: [u8; 16] = [
        0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0x00,
        0x00,
    ];
    let mut res = Vec::with_capacity(32 + 32 + version_blob.len() + 4);
    res.extend_from_slice(&MAGIC);
    res.extend_from_slice(&[0u8; 16]); // 空资源条目

    let ids_size: u32 = 8; // type/name 均为 0xFFFF + 序号
    let suffix_size: u32 = 16; // DataVersion + MemoryFlags + LanguageId + Version + Characteristics
    let header_size: u32 = 8 + ids_size + suffix_size;

    res.extend_from_slice(&(version_blob.len() as u32).to_le_bytes());
    res.extend_from_slice(&header_size.to_le_bytes());
    res.extend_from_slice(&0xFFFFu16.to_le_bytes());
    res.extend_from_slice(&RT_VERSION.to_le_bytes());
    res.extend_from_slice(&0xFFFFu16.to_le_bytes());
    res.extend_from_slice(&VERSION_RESOURCE_ID.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&0x0030u16.to_le_bytes()); // MemoryFlags: MOVEABLE | PURE
    res.extend_from_slice(&LANG_EN_US.to_le_bytes()); // LanguageId
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(version_blob);
    pad4(&mut res);
    res
}

fn cvtres_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for root_var in ["SystemRoot", "windir"] {
        if let Some(root) = env::var_os(root_var) {
            let root = PathBuf::from(root);
            for rel in [
                r"Microsoft.NET\Framework64\v4.0.30319\cvtres.exe",
                r"Microsoft.NET\Framework64\v2.0.50727\cvtres.exe",
                r"Microsoft.NET\Framework\v4.0.30319\cvtres.exe",
                r"Microsoft.NET\Framework\v2.0.50727\cvtres.exe",
            ] {
                let candidate = root.join(rel);
                if candidate.is_file() && !candidates.contains(&candidate) {
                    candidates.push(candidate);
                }
            }
        }
    }
    candidates.push(PathBuf::from("cvtres.exe"));
    candidates
}

/// 用系统自带的 cvtres.exe 把 `.res` 转成 COFF 目标文件。
fn compile_res_to_coff(res_path: &Path, out_dir: &Path, target_arch: &str) -> Option<PathBuf> {
    let machine = match target_arch {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => return None,
    };
    let obj_path = out_dir.join("rustrun_version.obj");
    for tool in cvtres_candidates() {
        let status = Command::new(&tool)
            .arg("/nologo")
            .arg(format!("/machine:{machine}"))
            .arg(format!("/out:{}", obj_path.display()))
            .arg(res_path)
            .status();
        if matches!(status, Ok(status) if status.success()) && obj_path.is_file() {
            return Some(obj_path);
        }
    }
    None
}

/// 没有 cvtres 的 GNU 环境下的回退：生成 .rc 供 windres 编译。
fn write_version_rc(path: &Path, version: &str, numbers: [u16; 4]) -> std::io::Result<()> {
    let [major, minor, patch, build] = numbers;
    let escaped_version = version.replace('\\', "\\\\").replace('"', "\\\"");
    let content = format!(
        "1 VERSIONINFO\nFILEVERSION {major},{minor},{patch},{build}\nPRODUCTVERSION {major},{minor},{patch},{build}\nFILEFLAGSMASK 0x3F\nFILEFLAGS 0x0\nFILEOS 0x40004\nFILETYPE 0x1\nFILESUBTYPE 0x0\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904b0\"\n    BEGIN\n      VALUE \"CompanyName\", \"RustRun\"\n      VALUE \"FileDescription\", \"RustRun - Low-memory Windows Quick Launcher\"\n      VALUE \"FileVersion\", \"{version}\"\n      VALUE \"InternalName\", \"rustrun\"\n      VALUE \"LegalCopyright\", \"MIT License\"\n      VALUE \"OriginalFilename\", \"rustrun.exe\"\n      VALUE \"ProductName\", \"RustRun\"\n      VALUE \"ProductVersion\", \"{version}\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x409, 1200\n  END\nEND\n",
        version = escaped_version
    );
    fs::write(path, content)
}

fn compile_rc_with_windres(rc_path: &Path, out_dir: &Path) -> Option<PathBuf> {
    let obj_path = out_dir.join("rustrun_version_windres.o");
    let status = Command::new("windres")
        .args([
            "-i",
            &rc_path.to_string_lossy(),
            "-o",
            &obj_path.to_string_lossy(),
            "-O",
            "coff",
        ])
        .status();
    if matches!(status, Ok(status) if status.success()) && obj_path.is_file() {
        Some(obj_path)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_nested_ref_watches_existing_ancestor() {
        let root = env::current_dir().unwrap();
        let missing = root.join(format!("rustrun-test-missing-ref-{}", std::process::id()));
        assert!(!missing.exists());
        let nested = missing.join("refs/heads/feat/test");
        assert_eq!(existing_ref_parent(&nested), Some(root.as_path()));
    }

    #[test]
    fn version_priority_and_hash_fallback() {
        let package = "0.2.1";
        assert_eq!(
            choose_version(
                Some("v1.2.3"),
                Some("v0.2.0"),
                Some("v0.1.0"),
                Some("0473e60"),
                package
            ),
            "v1.2.3"
        );
        assert_eq!(
            choose_version(
                None,
                Some("v0.2.0-1-g0473e60"),
                None,
                Some("0473e60"),
                package
            ),
            "v0.2.0-1-g0473e60"
        );
        assert_eq!(
            choose_version(None, None, Some("v0.2.1"), Some("0473e60"), package),
            "v0.2.1"
        );
        for hash in ["0473e60", "abc1234"] {
            let version = choose_version(None, None, None, Some(hash), package);
            assert_eq!(version, format!("v0.2.1+git.{hash}"));
            assert_eq!(parse_version_numbers(&version), [0, 2, 1, 0]);
        }
        assert_eq!(
            choose_version(Some(" "), None, None, None, package),
            "v0.2.1"
        );
    }

    #[test]
    fn version_numbers_and_string_word_lengths() {
        assert_eq!(parse_version_numbers("v1.2.3-4-gabc"), [1, 2, 3, 0]);
        assert_eq!(parse_version_numbers("v1.2.3.4"), [1, 2, 3, 4]);
        for value in ["RustRun", "v0.2.1", "版本😀"] {
            let block = string_block("FileVersion", value);
            let word = |offset| u16::from_le_bytes([block[offset], block[offset + 1]]) as usize;
            assert_eq!(word(0), block.len());
            assert_eq!(word(2), value.encode_utf16().count() + 1);
            assert_eq!(word(4), 1);
            let offset = (6 + utf16z("FileVersion").len() + 3) & !3;
            assert_eq!(&block[offset..offset + word(2) * 2], &utf16z(value));
        }
        let blob = build_version_blob("v1.2.3", [1, 2, 3, 0]);
        assert_eq!(u16::from_le_bytes([blob[2], blob[3]]), 52);
    }
}
