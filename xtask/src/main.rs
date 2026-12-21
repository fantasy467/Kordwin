//! Packaging / verification xtask (P5-B).
//!
//! Usage:
//!   cargo run -p xtask -- portable-win [--exe <path>] [--webview2-dll <path>] [--out <zip>]
//!
//! Produces `out/pearl-p5-portable-win.zip` containing:
//!   Pearl/pearl.exe
//!   Pearl/WebView2Loader.dll
//!   Pearl/README.txt      (<= 8 numbered Chinese lines)
//!   Pearl/run-pearl.bat   (launcher; logs go to %LOCALAPPDATA%\Pearl\logs)
//!   Pearl/logs/           (empty dir; runtime logs / crash reports land in the data dir)
//!
//! Packing is whitelist-only: database, cookies/auth, proxy config, test data
//! and build artifacts can never enter the archive. The exe is verified before
//! packing (x86-64, Windows GUI subsystem, imports WebView2Loader.dll and
//! crypt32.dll, no MinGW runtime DLLs).

mod pe;

use pearl_core::zip::{read_entries, ZipWriter};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const README: &str = "\
Pearl 便携版（Windows x64）
1. 解压整个文件夹到任意目录（不要只复制 pearl.exe）。
2. 双击 run-pearl.bat 或 pearl.exe 启动；首次启动会自动创建数据目录。
3. 数据与日志默认位于 %LOCALAPPDATA%\\Pearl（logs\\ 下为滚动日志与崩溃记录）。
4. 网络与代理在「设置 · 网络与代理」配置，诊断结果可一键复制。
5. 排查问题：在「设置 · 关于 → 导出诊断包」生成 zip（本地生成，不含 Cookie、密码或数据库）。
6. 系统需已安装 WebView2 运行时（Windows 11 已内置）；未签名程序如出现 SmartScreen 提示请选择「仍要运行」。
7. 卸载：退出程序后删除程序文件夹与 %LOCALAPPDATA%\\Pearl 即可（便携版不写注册表）。
8. 本程序无遥测、不自动上传任何数据；性能与稳定性以真机 G3/beta 验收为准。
";

pub const RUN_BAT: &str = "@echo off\r\n\
rem Pearl portable launcher. Logs: %LOCALAPPDATA%\\Pearl\\logs\r\n\
start \"\" \"%~dp0pearl.exe\" %*\r\n";

/// Verified portable zip in memory.
#[derive(Debug)]
pub struct PortableBuild {
    pub bytes: Vec<u8>,
    pub info: pe::PeInfo,
    pub entries: Vec<(String, u64)>,
}

/// Validate the exe bytes + DLL bytes and build the portable zip in memory.
pub fn build_portable_zip(
    exe_bytes: &[u8],
    webview2_bytes: &[u8],
    unix_time: u64,
) -> Result<PortableBuild, String> {
    if exe_bytes.is_empty() || webview2_bytes.is_empty() {
        return Err("exe or WebView2Loader.dll is empty".into());
    }
    let info = pe::parse_pe(exe_bytes)?;
    if info.machine != 0x8664 {
        return Err(format!(
            "exe machine {:#x} ({}) is not x86-64",
            info.machine,
            pe::machine_name(info.machine)
        ));
    }
    if info.subsystem != 2 {
        return Err(format!(
            "release exe subsystem {} ({}) is not Windows GUI (2); rebuild release",
            info.subsystem,
            pe::subsystem_name(info.subsystem)
        ));
    }
    if !pe::has_dll_ci(&info.dlls, "WebView2Loader.dll") {
        return Err("exe does not import WebView2Loader.dll".into());
    }
    if !pe::has_dll_ci(&info.dlls, "crypt32.dll") {
        return Err("exe does not import crypt32.dll".into());
    }
    let mingw = pe::mingw_runtime_dlls(&info.dlls);
    if !mingw.is_empty() {
        return Err(format!("exe imports MinGW runtime DLLs: {mingw:?}"));
    }
    let mut w = ZipWriter::new(unix_time);
    w.add_dir("Pearl");
    w.add_file("Pearl/pearl.exe", exe_bytes);
    w.add_file("Pearl/WebView2Loader.dll", webview2_bytes);
    w.add_file("Pearl/README.txt", README.as_bytes());
    w.add_file("Pearl/run-pearl.bat", RUN_BAT.as_bytes());
    w.add_dir("Pearl/logs");
    let entries = vec![
        ("Pearl/pearl.exe".to_string(), exe_bytes.len() as u64),
        (
            "Pearl/WebView2Loader.dll".to_string(),
            webview2_bytes.len() as u64,
        ),
        ("Pearl/README.txt".to_string(), README.len() as u64),
        ("Pearl/run-pearl.bat".to_string(), RUN_BAT.len() as u64),
        ("Pearl/logs/".to_string(), 0),
    ];
    let bytes = w.finish();
    Ok(PortableBuild {
        bytes,
        info,
        entries,
    })
}

/// Numbered Chinese lines in README (must be <= 8 per P5-B).
pub fn readme_numbered_lines(text: &str) -> usize {
    text.lines()
        .filter(|l| {
            let l = l.trim_start();
            l.chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
        })
        .count()
}

/// Locate `WebView2Loader.dll` (x64) from an explicit path, env var, local
/// file, or the Cargo registry (`webview2-com-sys-*/x64/WebView2Loader.dll`).
pub fn find_webview2_dll(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return p.is_file().then(|| p.to_path_buf());
    }
    if let Ok(envp) = std::env::var("PEARL_WEBVIEW2_LOADER_DLL") {
        let p = PathBuf::from(envp);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(p) = discover_webview2_in(Path::new(".")) {
        return Some(p);
    }
    let cargo_home = std::env::var("CARGO_HOME")
        .map(PathBuf::from)
        .ok()
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".cargo"))
        })?;
    discover_webview2_in(&cargo_home)
}

/// Search `<root>/registry/src/*/webview2-com-sys-*/x64/WebView2Loader.dll`
/// (also checks `<root>/WebView2Loader.dll`). Exposed for unit tests.
pub fn discover_webview2_in(root: &Path) -> Option<PathBuf> {
    let direct = root.join("WebView2Loader.dll");
    if direct.is_file() {
        return Some(direct);
    }
    let src_root = root.join("registry").join("src");
    for reg in std::fs::read_dir(&src_root).ok()?.flatten() {
        let reg_path = reg.path();
        let Ok(crates) = std::fs::read_dir(&reg_path) else {
            continue;
        };
        for c in crates.flatten() {
            let name = c.file_name().to_string_lossy().to_string();
            if name.starts_with("webview2-com-sys-") {
                let dll = c.path().join("x64").join("WebView2Loader.dll");
                if dll.is_file() {
                    return Some(dll);
                }
            }
        }
    }
    None
}

struct Args {
    exe: PathBuf,
    webview2: Option<PathBuf>,
    out: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let Some(cmd) = it.next() else {
        return Err(
            "usage: xtask portable-win [--exe <path>] [--webview2-dll <path>] [--out <zip>]".into(),
        );
    };
    if cmd != "portable-win" {
        return Err(format!(
            "unknown subcommand `{cmd}` (expected `portable-win`)"
        ));
    }
    let mut a = Args {
        exe: PathBuf::from("target/x86_64-pc-windows-gnu/release/pearl.exe"),
        webview2: None,
        out: PathBuf::from("out/pearl-p5-portable-win.zip"),
    };
    while let Some(flag) = it.next() {
        let mut val = || {
            it.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--exe" => a.exe = val()?,
            "--webview2-dll" => a.webview2 = Some(val()?),
            "--out" => a.out = val()?,
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    Ok(a)
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let exe_bytes =
        std::fs::read(&args.exe).map_err(|e| format!("read exe {}: {e}", args.exe.display()))?;
    let dll_path = find_webview2_dll(args.webview2.as_deref())
        .ok_or_else(|| "WebView2Loader.dll not found (pass --webview2-dll <path>)".to_string())?;
    let dll_bytes =
        std::fs::read(&dll_path).map_err(|e| format!("read {}: {e}", dll_path.display()))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let built = build_portable_zip(&exe_bytes, &dll_bytes, now)?;
    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(&args.out, &built.bytes).map_err(|e| e.to_string())?;
    // Self-verify: re-read the archive and confirm the exact whitelist.
    let entries = read_entries(&built.bytes)?;
    let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    let expected = [
        "Pearl/",
        "Pearl/pearl.exe",
        "Pearl/WebView2Loader.dll",
        "Pearl/README.txt",
        "Pearl/run-pearl.bat",
        "Pearl/logs/",
    ];
    if names != expected {
        return Err(format!("archive entries mismatch: {names:?}"));
    }
    println!(
        "PORTABLE_WIN exe={} machine={:#x}({}) subsystem={}({}) dlls={} webview2_import={} crypt32_import={} mingw_runtime={}",
        args.exe.display(),
        built.info.machine,
        pe::machine_name(built.info.machine),
        built.info.subsystem,
        pe::subsystem_name(built.info.subsystem),
        built.info.dlls.len(),
        u8::from(pe::has_dll_ci(&built.info.dlls, "WebView2Loader.dll")),
        u8::from(pe::has_dll_ci(&built.info.dlls, "crypt32.dll")),
        pe::mingw_runtime_dlls(&built.info.dlls).len(),
    );
    println!(
        "PORTABLE_WIN zip={} bytes={} readme_lines={} webview2_dll={}({} bytes)",
        args.out.display(),
        built.bytes.len(),
        readme_numbered_lines(README),
        dll_path.display(),
        dll_bytes.len()
    );
    for (name, size) in &built.entries {
        println!("  entry {name} {size} bytes");
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("xtask: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_gui_pe() -> Vec<u8> {
        pe::testutil::synth_pe(
            2,
            0x8664,
            &["WebView2Loader.dll", "crypt32.dll", "kernel32.dll"],
        )
    }

    #[test]
    fn readme_has_at_most_8_numbered_chinese_lines() {
        let n = readme_numbered_lines(README);
        assert!((6..=8).contains(&n), "README numbered lines = {n}");
        assert!(README.contains("run-pearl.bat"));
        assert!(README.contains("诊断包"));
        assert!(README.contains("WebView2"));
        assert!(README.lines().count() <= 9, "title + <=8 items");
        println!("XTASK readme numbered_lines={n} (<=8) PASS");
    }

    #[test]
    fn portable_zip_contains_exact_whitelist_and_validates_pe() {
        let exe = synth_gui_pe();
        let dll = b"MZ fake webview2 loader bytes";
        let built = build_portable_zip(&exe, dll, 1_797_868_800).unwrap();
        assert_eq!(built.info.subsystem, 2);
        let entries = read_entries(&built.bytes).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Pearl/",
                "Pearl/pearl.exe",
                "Pearl/WebView2Loader.dll",
                "Pearl/README.txt",
                "Pearl/run-pearl.bat",
                "Pearl/logs/"
            ]
        );
        let readme = entries
            .iter()
            .find(|e| e.name == "Pearl/README.txt")
            .unwrap();
        assert_eq!(readme.data, README.as_bytes());
        assert!(String::from_utf8_lossy(&readme.data).contains("8. 本程序无遥测"));
        let bat = entries
            .iter()
            .find(|e| e.name == "Pearl/run-pearl.bat")
            .unwrap();
        assert!(String::from_utf8_lossy(&bat.data).contains("pearl.exe"));
        println!(
            "XTASK portable_zip entries=6 bytes={} whitelist_only=PASS",
            built.bytes.len()
        );
    }

    #[test]
    fn rejects_console_or_mingw_or_missing_imports() {
        let dll = b"dll";
        // Console subsystem (debug-like) is rejected for release packaging.
        let console = pe::testutil::synth_pe(3, 0x8664, &["WebView2Loader.dll", "crypt32.dll"]);
        let err = build_portable_zip(&console, dll, 1).unwrap_err();
        assert!(err.contains("Windows GUI"), "err={err}");
        // MinGW runtime imports are rejected.
        let mingw = pe::testutil::synth_pe(
            2,
            0x8664,
            &["WebView2Loader.dll", "crypt32.dll", "libgcc_s_seh-1.dll"],
        );
        let err = build_portable_zip(&mingw, dll, 1).unwrap_err();
        assert!(err.contains("MinGW"), "err={err}");
        // Missing WebView2Loader.dll import is rejected.
        let no_wv = pe::testutil::synth_pe(2, 0x8664, &["crypt32.dll"]);
        let err = build_portable_zip(&no_wv, dll, 1).unwrap_err();
        assert!(err.contains("WebView2Loader.dll"), "err={err}");
        // Empty DLL is rejected.
        let ok = synth_gui_pe();
        assert!(build_portable_zip(&ok, b"", 1).is_err());
        println!("XTASK rejects console/mingw/missing-import/empty-dll PASS");
    }

    #[test]
    fn discovers_webview2_loader_in_cargo_layout() {
        let tmp = std::env::temp_dir().join(format!("xtask-wv2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let dll_dir = tmp.join("registry/src/index.example/webview2-com-sys-0.39.1/x64");
        std::fs::create_dir_all(&dll_dir).unwrap();
        let dll = dll_dir.join("WebView2Loader.dll");
        std::fs::write(&dll, b"MZ").unwrap();
        assert_eq!(discover_webview2_in(&tmp), Some(dll));
        // Direct file at root also works.
        let root2 = std::env::temp_dir().join(format!("xtask-wv2b-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root2);
        std::fs::create_dir_all(&root2).unwrap();
        std::fs::write(root2.join("WebView2Loader.dll"), b"MZ").unwrap();
        assert_eq!(
            discover_webview2_in(&root2),
            Some(root2.join("WebView2Loader.dll"))
        );
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::remove_dir_all(&root2);
        println!("XTASK discover webview2 loader from cargo layout PASS");
    }
}
