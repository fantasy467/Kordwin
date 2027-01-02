//! Packaging / verification xtask (P5-B).
//!
//! Usage:
//!   cargo run -p xtask -- portable-win [--exe <path>] [--webview2-dll <path>] [--out <zip>]
//!
//! Produces `out/kordwin-portable-win.zip` containing:
//!   Kordwin/kordwin.exe
//!   Kordwin/WebView2Loader.dll
//!   Kordwin/README.txt      (<= 8 numbered Chinese lines)
//!   Kordwin/run-kordwin.bat   (launcher; logs go to %LOCALAPPDATA%\Kordwin\logs)
//!   Kordwin/logs/           (empty dir; runtime logs / crash reports land in the data dir)
//!
//! Packing is whitelist-only: database, cookies/auth, proxy config, test data
//! and build artifacts can never enter the archive. The exe is verified before
//! packing (x86-64, Windows GUI subsystem, imports WebView2Loader.dll and
//! crypt32.dll, no MinGW runtime DLLs).

mod pe;

use ring::signature::KeyPair;

use kordwin_core::zip::{read_entries, ZipWriter};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Portable-edition README (title kept distinct from the installer edition).
pub const README_PORTABLE: &str = "\
Kordwin 便携版（Windows x64）
1. 解压整个文件夹到任意目录（不要只复制 kordwin.exe）。
2. 双击 run-kordwin.bat 或 kordwin.exe 启动；首次启动会显示引导，可随时跳过。
3. 数据与日志默认位于 %LOCALAPPDATA%\\Kordwin（logs\\ 下为滚动日志与崩溃记录），不写入程序文件夹。
4. 网络与代理在「设置 · 网络与代理」配置，诊断结果可一键复制。
5. 排查问题：在「设置 · 关于 → 导出诊断包」生成 zip（本地生成，不含 Cookie、密码或数据库）。
6. 系统需已安装 WebView2 运行时（Windows 11 已内置）；未签名程序如出现 SmartScreen 提示请选择「仍要运行」。
7. 卸载：退出程序后手动删除程序文件夹；用户数据在 %LOCALAPPDATA%\\Kordwin，如需清除请手动删除（安装版卸载默认保留数据）。
8. 本程序无遥测、不自动上传任何数据；更新在「设置 · 关于 → 软件更新」手动检查（自动检查默认关），更新源用环境变量 KORDWIN_UPDATE_FEED_URL 或配置 update.feed_url。
";

/// Installer-edition README (per-user install, update, data-preserving uninstall).
pub const README_INSTALLER: &str = "\
Kordwin 安装版（Windows x64）
1. 双击安装包（如 kordwin-setup-0.1.0.exe），按向导安装到当前用户目录 %LOCALAPPDATA%\\Programs\\Kordwin，无需管理员权限；未签名程序如出现 SmartScreen 提示请选择「更多信息 → 仍要运行」。
2. 安装完成后从开始菜单（或可选桌面快捷方式）启动 Kordwin；首次启动会显示引导，可随时跳过。
3. 网络与代理在「设置 · 网络与代理」配置（直连 / 跟随系统 / 手动），保存后可测试；诊断结果可一键复制。
4. 卸载默认保留用户数据 %LOCALAPPDATA%\\Kordwin（数据库、登录态、队列、日志）；可在卸载确认中显式选择一并删除，静默卸载 /S 始终保留。
5. 覆盖安装即升级：只替换程序文件，不修改或删除 %LOCALAPPDATA%\\Kordwin 中的数据库、登录态与播放队列。
6. 日志、诊断与崩溃记录位于 %LOCALAPPDATA%\\Kordwin\\logs；「设置 · 关于 → 导出诊断包」生成本地 zip（不含 Cookie、密码或数据库）。
7. 更新：在「设置 · 关于 → 软件更新」手动检查更新（自动检查默认关）；更新源通过环境变量 KORDWIN_UPDATE_FEED_URL 或配置项 update.feed_url 指定。
8. 本程序无遥测、不自动上传任何数据；性能与稳定性以真机 G3/beta 验收为准。
";

/// G3 candidate checklist README bundled in `out/kordwin-g3-win.zip` (<=8 lines).
pub const G3_README: &str = "\
Kordwin P5 G3 候选包（Windows x64）
1. 安装：运行 kordwin-setup-0.1.0.exe（无需管理员）；若出现 SmartScreen 未签名提示属预期，点「更多信息 → 仍要运行」，按向导装到 %LOCALAPPDATA%\\Programs\\Kordwin。
2. 启动：从开始菜单打开 Kordwin，确认主窗口出现；首次引导可用键盘操作或跳过，设置·关于显示版本与构建哈希。
3. 联网：在「设置 · 网络与代理」配置代理（或直连/跟随系统），保存并测试后搜索/播放一首歌（能听声更好）。
4. 重启保留：关闭并重新启动 Kordwin，确认代理、主题、语言设置与播放队列仍在。
5. 覆盖安装：再运行一次安装包覆盖升级，确认登录态（%LOCALAPPDATA%\\Kordwin\\auth）与队列、设置仍在。
6. 卸载：用系统卸载或运行 run-g3.ps1 -Uninstall（/S 静默卸载），确认默认保留 %LOCALAPPDATA%\\Kordwin（数据库、auth、队列、日志）。
7. 收集证据：运行 powershell -ExecutionPolicy Bypass -File run-g3.ps1（可选 -SilentInstall / -Launch），输出与日志、perf 报告会复制到 .\\kordwin-g3-out\\。
8. 可选更新：设置环境变量 KORDWIN_UPDATE_FEED_URL 指向有效更新源，在「设置 · 关于 → 软件更新」点检查更新→下载→安装（自动检查默认关），并记录结果。
";

/// PS 5.1-compatible, non-admin helper for G3 testers (ASCII only so it parses
/// identically without BOM on Windows PowerShell 5.1). Collects only logs and
/// perf reports (never auth/, kordwin.db or cookies) into a local out dir.
pub const RUN_G3_PS1: &str = r#"# Kordwin P5 G3 helper (Windows PowerShell 5.1 compatible, no admin required).
# Usage: powershell -ExecutionPolicy Bypass -File .\run-g3.ps1 [-SilentInstall] [-Launch] [-Uninstall]
param(
  [switch]$SilentInstall,
  [switch]$Launch,
  [switch]$Uninstall,
  [string]$Installer = (Join-Path $PSScriptRoot 'kordwin-setup-0.1.0.exe'),
  [string]$OutDir = (Join-Path $PSScriptRoot 'kordwin-g3-out')
)
$ErrorActionPreference = 'Continue'
$dataDir = Join-Path $env:LOCALAPPDATA 'Kordwin'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Kordwin'
$logDir = Join-Path $dataDir 'logs'
if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir | Out-Null }
$transcript = Join-Path $OutDir 'run-g3.log'
try { Start-Transcript -Path $transcript -Append | Out-Null } catch {}
function Write-Step([string]$msg) {
  $line = '[{0}] {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $msg
  Write-Host $line
  Add-Content -Path (Join-Path $OutDir 'summary.txt') -Value $line -Encoding UTF8
}
function Copy-Logs([string]$tag) {
  $dst = Join-Path $OutDir ('logs-' + $tag)
  if (Test-Path $logDir) {
    if (-not (Test-Path $dst)) { New-Item -ItemType Directory -Path $dst | Out-Null }
    foreach ($pat in @('kordwin.log*', 'perf-report.txt', 'crash-*.txt')) {
      Get-ChildItem -Path $logDir -Filter $pat -ErrorAction SilentlyContinue | ForEach-Object {
        Copy-Item -Path $_.FullName -Destination (Join-Path $dst $_.Name) -Force -ErrorAction SilentlyContinue
      }
    }
    # perf reports may also be written next to the exe by --perf-report; copy only perf-report*.txt.
    Get-ChildItem -Path $dataDir -Filter 'perf-report*.txt' -ErrorAction SilentlyContinue | ForEach-Object {
      Copy-Item -Path $_.FullName -Destination (Join-Path $dst $_.Name) -Force -ErrorAction SilentlyContinue
    }
    Write-Step ("collected logs tag={0} dir={1}" -f $tag, $dst)
  } else {
    Write-Step ("logs dir not found: {0}" -f $logDir)
  }
}
function Snapshot-Process {
  $p = Get-Process -Name 'kordwin' -ErrorAction SilentlyContinue
  if ($p) {
    foreach ($x in $p) {
      Write-Step ("kordwin process pid={0} working_set_mb={1:N1} private_mb={2:N1} cpu_s={3:N1}" -f $x.Id, ($x.WorkingSet64 / 1MB), ($x.PrivateMemorySize64 / 1MB), $x.CPU)
    }
    $p | Select-Object Id, WorkingSet64, PrivateMemorySize64, CPU | Format-Table -AutoSize | Out-String | Add-Content -Path (Join-Path $OutDir 'process-info.txt') -Encoding UTF8
  } else {
    Write-Step 'kordwin process not running'
  }
}
Write-Step ("G3 helper start user={0} os={1} out={2}" -f $env:USERNAME, [System.Environment]::OSVersion.VersionString, $OutDir)
Write-Step ("data_dir_exists={0} install_dir_exists={1}" -f (Test-Path $dataDir), (Test-Path $installDir))
Copy-Logs 'before'
Snapshot-Process
if ($SilentInstall) {
  if (-not (Test-Path $Installer)) {
    Write-Step ("installer not found: {0}" -f $Installer)
  } else {
    Write-Step ("silent install start: {0} /S" -f $Installer)
    $proc = Start-Process -FilePath $Installer -ArgumentList '/S' -PassThru -Wait
    Write-Step ("silent install exit_code={0}" -f $proc.ExitCode)
    Write-Step ("installed_exe_exists={0}" -f (Test-Path (Join-Path $installDir 'kordwin.exe')))
  }
}
if ($Launch) {
  $exe = Join-Path $installDir 'kordwin.exe'
  if (-not (Test-Path $exe)) { $exe = Join-Path $PSScriptRoot 'kordwin.exe' }
  if (Test-Path $exe) {
    Write-Step ("launching {0}" -f $exe)
    Start-Process -FilePath $exe | Out-Null
    Start-Sleep -Seconds 12
    Snapshot-Process
  } else {
    Write-Step 'kordwin.exe not found for -Launch'
  }
}
if ($Uninstall) {
  $uninst = Join-Path $installDir 'uninstall.exe'
  if (Test-Path $uninst) {
    Write-Step 'silent uninstall start: uninstall.exe /S'
    $proc = Start-Process -FilePath $uninst -ArgumentList '/S' -PassThru -Wait
    Write-Step ("silent uninstall exit_code={0}" -f $proc.ExitCode)
  } else {
    Write-Step ("uninstaller not found: {0}" -f $uninst)
  }
  Write-Step ("after_uninstall data_dir_preserved={0} (default policy: keep user data)" -f (Test-Path $dataDir))
}
Copy-Logs 'after'
Snapshot-Process
Write-Step 'G3 helper done. Collected files are local only; nothing is uploaded.'
try { Stop-Transcript | Out-Null } catch {}
"#;

pub const RUN_BAT: &str = "@echo off\r\n\
rem Kordwin portable launcher. Logs: %LOCALAPPDATA%\\Kordwin\\logs\r\n\
start \"\" \"%~dp0kordwin.exe\" %*\r\n";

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
    if !webview2_bytes.starts_with(b"MZ") {
        return Err("WebView2Loader.dll does not start with an MZ header".into());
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
    w.add_dir("Kordwin");
    w.add_file("Kordwin/kordwin.exe", exe_bytes);
    w.add_file("Kordwin/WebView2Loader.dll", webview2_bytes);
    w.add_file("Kordwin/README.txt", README_PORTABLE.as_bytes());
    w.add_file("Kordwin/run-kordwin.bat", RUN_BAT.as_bytes());
    w.add_dir("Kordwin/logs");
    let entries = vec![
        ("Kordwin/kordwin.exe".to_string(), exe_bytes.len() as u64),
        (
            "Kordwin/WebView2Loader.dll".to_string(),
            webview2_bytes.len() as u64,
        ),
        (
            "Kordwin/README.txt".to_string(),
            README_PORTABLE.len() as u64,
        ),
        ("Kordwin/run-kordwin.bat".to_string(), RUN_BAT.len() as u64),
        ("Kordwin/logs/".to_string(), 0),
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
    if let Ok(envp) = std::env::var("KORDWIN_WEBVIEW2_LOADER_DLL") {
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

#[derive(Clone, Debug)]
struct WinArgs {
    exe: PathBuf,
    webview2: Option<PathBuf>,
    out: Option<PathBuf>,
}

enum Cmd {
    PortableWin(WinArgs),
    SetupWin(WinArgs),
    UpdateKeygen {
        key: PathBuf,
        force: bool,
    },
    UpdateSign {
        file: PathBuf,
        key: PathBuf,
        out: PathBuf,
    },
    UpdateVerify {
        file: PathBuf,
        pubkey: String,
    },
    G3Win {
        setup: Option<PathBuf>,
        portable: Option<PathBuf>,
        out: Option<PathBuf>,
    },
}

const USAGE: &str = "usage: xtask <portable-win|setup-win|update-keygen|update-sign|update-verify> [options]\n  portable-win [--exe <path>] [--webview2-dll <path>] [--out <zip>]\n  setup-win [--exe <path>] [--webview2-dll <path>] [--out <exe>]\n  update-keygen [--key <path>] [--force]\n  update-sign --file <unsigned.json> [--key <path>] --out <signed.json>\n  update-verify --file <manifest.json> --pubkey <hex>\n  g3-win [--setup <exe>] [--portable <zip>] [--out <zip>]";

fn default_signing_key() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    home.join(".kordwin-update-signing.key")
}

fn parse_args() -> Result<Cmd, String> {
    let mut it = std::env::args().skip(1);
    let Some(cmd) = it.next() else {
        return Err(USAGE.into());
    };
    match cmd.as_str() {
        "portable-win" | "setup-win" => {
            let mut exe = PathBuf::from("target/x86_64-pc-windows-gnu/release/kordwin.exe");
            let mut webview2 = None;
            let mut out = None;
            while let Some(flag) = it.next() {
                let mut val = || {
                    it.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| format!("{flag} needs a value"))
                };
                match flag.as_str() {
                    "--exe" => exe = val()?,
                    "--webview2-dll" => webview2 = Some(val()?),
                    "--out" => out = Some(val()?),
                    other => return Err(format!("unknown flag `{other}`")),
                }
            }
            let wa = WinArgs { exe, webview2, out };
            Ok(if cmd == "portable-win" {
                Cmd::PortableWin(wa)
            } else {
                Cmd::SetupWin(wa)
            })
        }
        "update-keygen" => {
            let mut key = default_signing_key();
            let mut force = false;
            while let Some(flag) = it.next() {
                match flag.as_str() {
                    "--key" => {
                        key = PathBuf::from(
                            it.next().ok_or_else(|| "--key needs a value".to_string())?,
                        )
                    }
                    "--force" => force = true,
                    other => return Err(format!("unknown flag `{other}`")),
                }
            }
            Ok(Cmd::UpdateKeygen { key, force })
        }
        "update-sign" => {
            let mut file = None;
            let mut key = default_signing_key();
            let mut out = None;
            while let Some(flag) = it.next() {
                let mut val = || {
                    it.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| format!("{flag} needs a value"))
                };
                match flag.as_str() {
                    "--file" => file = Some(val()?),
                    "--key" => key = val()?,
                    "--out" => out = Some(val()?),
                    other => return Err(format!("unknown flag `{other}`")),
                }
            }
            Ok(Cmd::UpdateSign {
                file: file.ok_or("--file is required")?,
                key,
                out: out.ok_or("--out is required")?,
            })
        }
        "update-verify" => {
            let mut file = None;
            let mut pubkey = None;
            while let Some(flag) = it.next() {
                let mut val = || it.next().ok_or_else(|| format!("{flag} needs a value"));
                match flag.as_str() {
                    "--file" => file = Some(PathBuf::from(val()?)),
                    "--pubkey" => pubkey = Some(val()?),
                    other => return Err(format!("unknown flag `{other}`")),
                }
            }
            Ok(Cmd::UpdateVerify {
                file: file.ok_or("--file is required")?,
                pubkey: pubkey.ok_or("--pubkey is required")?,
            })
        }
        "g3-win" => {
            let mut setup = None;
            let mut portable = None;
            let mut out = None;
            while let Some(flag) = it.next() {
                let mut val = || {
                    it.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| format!("{flag} needs a value"))
                };
                match flag.as_str() {
                    "--setup" => setup = Some(val()?),
                    "--portable" => portable = Some(val()?),
                    "--out" => out = Some(val()?),
                    other => return Err(format!("unknown flag `{other}`")),
                }
            }
            Ok(Cmd::G3Win {
                setup,
                portable,
                out,
            })
        }
        other => Err(format!("unknown subcommand `{other}`\n{USAGE}")),
    }
}

/// Shared release-exe gate (machine / GUI subsystem / imports / no MinGW runtime).
fn validate_release_exe(info: &pe::PeInfo) -> Result<(), String> {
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
    Ok(())
}

fn resolve_inputs(wa: &WinArgs) -> Result<(Vec<u8>, Vec<u8>, pe::PeInfo, PathBuf), String> {
    let exe_bytes =
        std::fs::read(&wa.exe).map_err(|e| format!("read exe {}: {e}", wa.exe.display()))?;
    let info = pe::parse_pe(&exe_bytes)?;
    validate_release_exe(&info)?;
    let dll_path = find_webview2_dll(wa.webview2.as_deref())
        .ok_or_else(|| "WebView2Loader.dll not found (pass --webview2-dll <path>)".to_string())?;
    let dll_bytes =
        std::fs::read(&dll_path).map_err(|e| format!("read {}: {e}", dll_path.display()))?;
    if !dll_bytes.starts_with(b"MZ") {
        return Err(format!(
            "{} is not a PE DLL (missing MZ header)",
            dll_path.display()
        ));
    }
    Ok((exe_bytes, dll_bytes, info, dll_path))
}

fn run_portable_win(wa: &WinArgs) -> Result<(), String> {
    let (exe_bytes, dll_bytes, info, dll_path) = resolve_inputs(wa)?;
    let out = wa
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from("out/kordwin-portable-win.zip"));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let built = build_portable_zip(&exe_bytes, &dll_bytes, now)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(&out, &built.bytes).map_err(|e| e.to_string())?;
    // Self-verify: re-read the archive and confirm the exact whitelist.
    let entries = read_entries(&built.bytes)?;
    let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    let expected = [
        "Kordwin/",
        "Kordwin/kordwin.exe",
        "Kordwin/WebView2Loader.dll",
        "Kordwin/README.txt",
        "Kordwin/run-kordwin.bat",
        "Kordwin/logs/",
    ];
    if names != expected {
        return Err(format!("archive entries mismatch: {names:?}"));
    }
    println!(
        "PORTABLE_WIN exe={} machine={:#x}({}) subsystem={}({}) dlls={} webview2_import={} crypt32_import={} mingw_runtime={}",
        wa.exe.display(),
        info.machine,
        pe::machine_name(info.machine),
        info.subsystem,
        pe::subsystem_name(info.subsystem),
        info.dlls.len(),
        u8::from(pe::has_dll_ci(&info.dlls, "WebView2Loader.dll")),
        u8::from(pe::has_dll_ci(&info.dlls, "crypt32.dll")),
        pe::mingw_runtime_dlls(&info.dlls).len(),
    );
    println!(
        "PORTABLE_WIN zip={} bytes={} readme_lines={} webview2_dll={}({} bytes)",
        out.display(),
        built.bytes.len(),
        readme_numbered_lines(README_PORTABLE),
        dll_path.display(),
        dll_bytes.len()
    );
    for (name, size) in &built.entries {
        println!("  entry {name} {size} bytes");
    }
    Ok(())
}

fn run_setup_win(wa: &WinArgs) -> Result<(), String> {
    let (exe_bytes, dll_bytes, info, dll_path) = resolve_inputs(wa)?;
    let version = env!("CARGO_PKG_VERSION");
    let out = wa
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!("out/kordwin-setup-{version}.exe")));
    // Staging dir: only the three whitelisted files (never scans user dirs).
    let stage = PathBuf::from("target/kordwin-setup-stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    std::fs::write(stage.join("kordwin.exe"), &exe_bytes).map_err(|e| e.to_string())?;
    std::fs::write(stage.join("WebView2Loader.dll"), &dll_bytes).map_err(|e| e.to_string())?;
    std::fs::write(stage.join("README.txt"), README_INSTALLER.as_bytes())
        .map_err(|e| e.to_string())?;
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let stage_abs = cwd.join(&stage);
    let out_abs = if out.is_absolute() {
        out.clone()
    } else {
        cwd.join(&out)
    };
    if let Some(parent) = out_abs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(&out_abs);
    let script = cwd.join("packaging/nsis/kordwin.nsi");
    if !script.is_file() {
        return Err(format!("NSIS script missing: {}", script.display()));
    }
    let output = std::process::Command::new("makensis")
        .arg("-V2")
        .arg(format!("-DSTAGE={}", stage_abs.display()))
        .arg(format!("-DOUTFILE={}", out_abs.display()))
        .arg(format!("-DVERSION={version}"))
        .arg(&script)
        .output()
        .map_err(|e| format!("failed to run makensis (is nsis installed?): {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    println!("MAKENSIS_BEGIN\n{stdout}{stderr}MAKENSIS_END");
    if !output.status.success() {
        return Err(format!("makensis failed with status {}", output.status));
    }
    let bytes = std::fs::metadata(&out_abs)
        .map_err(|e| format!("installer not produced: {e}"))?
        .len();
    let budget = 35 * 1024 * 1024;
    if bytes > budget {
        return Err(format!(
            "installer {bytes} B exceeds 35MB budget ({budget} B)"
        ));
    }
    println!(
        "SETUP_WIN out={} bytes={} version={} exe_bytes={} dll_bytes={} dll={} PE: machine={:#x}({}) subsystem={}({}) webview2_import={} crypt32_import={} mingw_runtime={} stage_files=kordwin.exe,WebView2Loader.dll,README.txt",
        out.display(),
        bytes,
        version,
        exe_bytes.len(),
        dll_bytes.len(),
        dll_path.display(),
        info.machine,
        pe::machine_name(info.machine),
        info.subsystem,
        pe::subsystem_name(info.subsystem),
        u8::from(pe::has_dll_ci(&info.dlls, "WebView2Loader.dll")),
        u8::from(pe::has_dll_ci(&info.dlls, "crypt32.dll")),
        pe::mingw_runtime_dlls(&info.dlls).len(),
    );
    Ok(())
}

fn pubkey_fingerprint(pk_hex: &str) -> String {
    let pk = kordwin_core::update::decode_hex(pk_hex).unwrap_or_default();
    kordwin_core::update::sha256_hex(&pk)
}

fn load_signing_key(path: &Path) -> Result<ring::signature::Ed25519KeyPair, String> {
    let hex = std::fs::read_to_string(path)
        .map_err(|e| format!("read signing key {}: {e}", path.display()))?;
    let pkcs8 = kordwin_core::update::decode_hex(&hex)
        .ok_or_else(|| "signing key file is not valid hex".to_string())?;
    ring::signature::Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| "signing key is not a valid Ed25519 PKCS#8 document".to_string())
}

fn run_update_keygen(key: &Path, force: bool) -> Result<(), String> {
    if key.exists() && !force {
        return Err(format!(
            "signing key already exists at {} (refusing to overwrite; use --force to rotate)",
            key.display()
        ));
    }
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "key generation failed".to_string())?;
    let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "generated key invalid".to_string())?;
    if let Some(parent) = key.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(key, kordwin_core::update::encode_hex(pkcs8.as_ref()))
        .map_err(|e| format!("write key: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(key, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("chmod 600 failed: {e}"))?;
    }
    let pk_hex = kordwin_core::update::encode_hex(kp.public_key().as_ref());
    println!(
        "UPDATE_KEYGEN key={} pubkey={} fingerprint={}",
        key.display(),
        pk_hex,
        pubkey_fingerprint(&pk_hex)
    );
    Ok(())
}

fn sign_manifest_json(unsigned_json: &[u8], key_path: &Path) -> Result<(String, String), String> {
    let mut m: kordwin_core::update::UpdateManifest =
        serde_json::from_slice(unsigned_json).map_err(|e| format!("parse manifest: {e}"))?;
    let kp = load_signing_key(key_path)?;
    let sig = kp.sign(&kordwin_core::update::canonical_payload(&m));
    m.signature = Some(kordwin_core::update::encode_hex(sig.as_ref()));
    let pk_hex = kordwin_core::update::encode_hex(kp.public_key().as_ref());
    let out = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?;
    Ok((out, pk_hex))
}

fn run_update_sign(file: &Path, key: &Path, out: &Path) -> Result<(), String> {
    let raw = std::fs::read(file).map_err(|e| format!("read {}: {e}", file.display()))?;
    let (signed, pk_hex) = sign_manifest_json(&raw, key)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(out, &signed).map_err(|e| format!("write {}: {e}", out.display()))?;
    let m: kordwin_core::update::UpdateManifest =
        serde_json::from_str(&signed).map_err(|e| e.to_string())?;
    println!(
        "UPDATE_SIGN version={} out={} pubkey={} fingerprint={}",
        m.version,
        out.display(),
        pk_hex,
        pubkey_fingerprint(&pk_hex)
    );
    Ok(())
}

fn run_update_verify(file: &Path, pubkey_hex: &str) -> Result<(), String> {
    let raw = std::fs::read(file).map_err(|e| format!("read {}: {e}", file.display()))?;
    let m = kordwin_core::update::verify_manifest_with_key(pubkey_hex, &raw)
        .map_err(|e| format!("manifest rejected: {e}"))?;
    println!(
        "UPDATE_VERIFY ok version={} sha256={} url={}",
        m.version, m.sha256, m.url
    );
    Ok(())
}

/// Build the G3 candidate bundle: setup exe + portable zip + G3 checklist
/// README (<=8 numbered Chinese lines) + run-g3.ps1 helper (PS5.1, no admin).
pub fn build_g3_bundle(
    setup_bytes: &[u8],
    portable_bytes: &[u8],
    unix_time: u64,
) -> Result<Vec<u8>, String> {
    let info = pe::parse_pe(setup_bytes)?;
    if info.machine != 0x8664 && info.machine != 0x014c {
        return Err(format!("unexpected installer machine {:#x}", info.machine));
    }
    if !setup_bytes.starts_with(b"MZ") {
        return Err("installer is not a PE file (missing MZ)".into());
    }
    if !portable_bytes.starts_with(b"PK") {
        return Err("portable archive is not a zip (missing PK)".into());
    }
    let mut w = ZipWriter::new(unix_time);
    w.add_file("kordwin-setup-0.1.0.exe", setup_bytes);
    w.add_file("kordwin-portable-win.zip", portable_bytes);
    w.add_file("README.txt", G3_README.as_bytes());
    w.add_file("run-g3.ps1", RUN_G3_PS1.as_bytes());
    Ok(w.finish())
}

fn run_g3_win(
    setup: Option<PathBuf>,
    portable: Option<PathBuf>,
    out: Option<PathBuf>,
) -> Result<(), String> {
    let version = env!("CARGO_PKG_VERSION");
    let setup = setup.unwrap_or_else(|| PathBuf::from(format!("out/kordwin-setup-{version}.exe")));
    let portable = portable.unwrap_or_else(|| PathBuf::from("out/kordwin-portable-win.zip"));
    let out = out.unwrap_or_else(|| PathBuf::from("out/kordwin-g3-win.zip"));
    let setup_bytes =
        std::fs::read(&setup).map_err(|e| format!("read {}: {e}", setup.display()))?;
    let portable_bytes =
        std::fs::read(&portable).map_err(|e| format!("read {}: {e}", portable.display()))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let bytes = build_g3_bundle(&setup_bytes, &portable_bytes, now)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(&out, &bytes).map_err(|e| e.to_string())?;
    let entries = read_entries(&bytes)?;
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    let expected = [
        "kordwin-setup-0.1.0.exe",
        "kordwin-portable-win.zip",
        "README.txt",
        "run-g3.ps1",
    ];
    if names != expected {
        return Err(format!("g3 bundle entries mismatch: {names:?}"));
    }
    println!(
        "G3_WIN out={} bytes={} entries={} setup_bytes={} portable_bytes={} g3_readme_lines={} run_g3_ps1_bytes={}",
        out.display(),
        bytes.len(),
        names.len(),
        setup_bytes.len(),
        portable_bytes.len(),
        readme_numbered_lines(G3_README),
        RUN_G3_PS1.len()
    );
    for e in &entries {
        println!("  entry {} {} bytes", e.name, e.data.len());
    }
    Ok(())
}

fn run() -> Result<(), String> {
    match parse_args()? {
        Cmd::PortableWin(wa) => run_portable_win(&wa),
        Cmd::SetupWin(wa) => run_setup_win(&wa),
        Cmd::UpdateKeygen { key, force } => run_update_keygen(&key, force),
        Cmd::UpdateSign { file, key, out } => run_update_sign(&file, &key, &out),
        Cmd::UpdateVerify { file, pubkey } => run_update_verify(&file, &pubkey),
        Cmd::G3Win {
            setup,
            portable,
            out,
        } => run_g3_win(setup, portable, out),
    }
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
        let n = readme_numbered_lines(README_PORTABLE);
        assert!((6..=8).contains(&n), "portable README numbered lines = {n}");
        assert!(README_PORTABLE.starts_with("Kordwin 便携版（Windows x64）"));
        assert!(README_PORTABLE.contains("run-kordwin.bat"));
        assert!(README_PORTABLE.contains("诊断包"));
        assert!(README_PORTABLE.contains("WebView2"));
        assert!(README_PORTABLE.lines().count() <= 9, "title + <=8 items");
        let m = readme_numbered_lines(README_INSTALLER);
        assert!(
            (6..=8).contains(&m),
            "installer README numbered lines = {m}"
        );
        assert!(README_INSTALLER.starts_with("Kordwin 安装版（Windows x64）"));
        assert_ne!(README_INSTALLER, README_PORTABLE);
        assert!(README_INSTALLER.contains("SmartScreen"));
        assert!(README_INSTALLER.contains("卸载默认保留用户数据"));
        assert!(README_INSTALLER.contains("KORDWIN_UPDATE_FEED_URL"));
        assert!(README_INSTALLER.lines().count() <= 9, "title + <=8 items");
        let g = readme_numbered_lines(G3_README);
        assert!((6..=8).contains(&g), "G3 README numbered lines = {g}");
        assert!(G3_README.contains("SmartScreen") && G3_README.contains("run-g3.ps1"));
        assert!(G3_README.lines().count() <= 9);
        println!(
            "XTASK readme portable_lines={n} installer_lines={m} g3_lines={g} titles_split=PASS"
        );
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
                "Kordwin/",
                "Kordwin/kordwin.exe",
                "Kordwin/WebView2Loader.dll",
                "Kordwin/README.txt",
                "Kordwin/run-kordwin.bat",
                "Kordwin/logs/"
            ]
        );
        let readme = entries
            .iter()
            .find(|e| e.name == "Kordwin/README.txt")
            .unwrap();
        assert_eq!(readme.data, README_PORTABLE.as_bytes());
        assert!(String::from_utf8_lossy(&readme.data).contains("8. 本程序无遥测"));
        assert!(String::from_utf8_lossy(&readme.data).starts_with("Kordwin 便携版（Windows x64）"));
        let bat = entries
            .iter()
            .find(|e| e.name == "Kordwin/run-kordwin.bat")
            .unwrap();
        assert!(String::from_utf8_lossy(&bat.data).contains("kordwin.exe"));
        println!(
            "XTASK portable_zip entries=6 bytes={} whitelist_only=PASS",
            built.bytes.len()
        );
    }

    #[test]
    fn rejects_console_or_mingw_or_missing_imports() {
        let dll = b"MZ dll";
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

    #[test]
    fn readme_mentions_uninstall_keeps_user_data() {
        // Installer README documents the uninstall policy; portable README points to it.
        assert!(README_INSTALLER.contains("卸载默认保留用户数据"));
        assert!(README_INSTALLER.contains("显式选择一并删除"));
        assert!(README_PORTABLE.contains("安装版卸载默认保留数据"));
        assert!(!README_PORTABLE.contains("Kordwin 安装版（Windows x64）"));
        println!("XTASK readme uninstall_keeps_data=installer_documented portable_ref=PASS");
    }

    #[test]
    fn g3_bundle_contains_setup_portable_checklist_and_ps1() {
        let setup = synth_gui_pe();
        let portable = b"PK\x03\x04 fake portable zip".to_vec();
        let bytes = build_g3_bundle(&setup, &portable, 1_797_868_800).unwrap();
        let entries = read_entries(&bytes).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "kordwin-setup-0.1.0.exe",
                "kordwin-portable-win.zip",
                "README.txt",
                "run-g3.ps1"
            ]
        );
        let readme = entries.iter().find(|e| e.name == "README.txt").unwrap();
        let text = String::from_utf8_lossy(&readme.data);
        assert_eq!(text, G3_README);
        assert!(readme_numbered_lines(&text) <= 8);
        let ps1 = entries.iter().find(|e| e.name == "run-g3.ps1").unwrap();
        let script = String::from_utf8_lossy(&ps1.data);
        assert!(
            RUN_G3_PS1.is_ascii(),
            "run-g3.ps1 must be ASCII-safe for PS5.1"
        );
        for needle in [
            "param(",
            "[switch]$SilentInstall",
            "[switch]$Launch",
            "[switch]$Uninstall",
            "'/S'",
            "LOCALAPPDATA",
            "kordwin.log",
            "perf-report",
            "Get-Process",
            "Start-Transcript",
        ] {
            assert!(script.contains(needle), "run-g3.ps1 missing {needle}");
        }
        assert!(!script.contains("RunAs") && !script.contains("Administrator"));
        // Bad inputs rejected.
        assert!(build_g3_bundle(b"not pe", &portable, 1).is_err());
        assert!(build_g3_bundle(&setup, b"not a zip", 1).is_err());
        println!(
            "XTASK g3_bundle entries=4 bytes={} ps1_ascii=1 no_admin=1 checklist_lines={} PASS",
            bytes.len(),
            readme_numbered_lines(&text)
        );
    }

    #[test]
    fn portable_rejects_non_mz_webview2_dll() {
        let exe = synth_gui_pe();
        let err = build_portable_zip(&exe, b"not a dll", 1).unwrap_err();
        assert!(err.contains("MZ"), "err={err}");
        println!("XTASK rejects non-MZ WebView2Loader.dll PASS");
    }

    #[test]
    fn update_keygen_sign_verify_roundtrip_with_temp_key() {
        let tmp = std::env::temp_dir().join(format!(
            "xtask-updkey-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let key_path = tmp.join("signing.key");
        // Generate key (chmod 600 on unix).
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pk_hex = kordwin_core::update::encode_hex(kp.public_key().as_ref());
        std::fs::write(&key_path, kordwin_core::update::encode_hex(pkcs8.as_ref())).unwrap();
        let unsigned = kordwin_core::update::UpdateManifest {
            version: "0.2.0".into(),
            notes: "notes".into(),
            url: "https://example.invalid/kordwin-setup-0.2.0.exe".into(),
            sha256: "b".repeat(64),
            published_at: "2026-12-21T00:00:00Z".into(),
            signature: None,
        };
        let raw = serde_json::to_vec(&unsigned).unwrap();
        let (signed, pk2) = sign_manifest_json(&raw, &key_path).unwrap();
        assert_eq!(pk2, pk_hex);
        let m = kordwin_core::update::verify_manifest_with_key(&pk_hex, signed.as_bytes()).unwrap();
        assert_eq!(m.version, "0.2.0");
        assert_eq!(m.signature.as_deref().map(|s| s.len()), Some(128));
        // Tamper → rejected.
        let tampered = signed.replace("\"notes\": \"notes\"", "\"notes\": \"evil\"");
        assert!(
            kordwin_core::update::verify_manifest_with_key(&pk_hex, tampered.as_bytes()).is_err()
        );
        // Wrong pubkey → rejected.
        assert!(
            kordwin_core::update::verify_manifest_with_key(&"0".repeat(64), signed.as_bytes())
                .is_err()
        );
        println!("XTASK update_sign_verify roundtrip=PASS tamper_rejected=PASS");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn nsis_script_contract_keeps_user_data_and_registers_uninstall() {
        let nsi = include_str!("../../packaging/nsis/kordwin.nsi");
        // Per-user install, no admin elevation.
        assert!(nsi.contains("RequestExecutionLevel user"));
        assert!(nsi.contains("InstallDir \"$LOCALAPPDATA\\Programs\\Kordwin\""));
        // Start-menu shortcut always, desktop shortcut optional section.
        assert!(nsi.contains("CreateShortcut \"$SMPROGRAMS\\Kordwin\\Kordwin.lnk\""));
        assert!(nsi.contains("Section \"桌面快捷方式（可选）\""));
        // HKCU uninstall registration fields + silent uninstall switch.
        for key in [
            "DisplayName",
            "DisplayVersion",
            "InstallLocation",
            "UninstallString",
            "QuietUninstallString",
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Kordwin",
            "WriteUninstaller",
        ] {
            assert!(nsi.contains(key), "NSIS script missing {key}");
        }
        assert!(nsi.contains("uninstall.exe\" /S"));
        assert!(nsi.contains("IfSilent kordwin_keep_data"));
        // User data dir is only ever deleted in uninstall, behind an explicit
        // interactive opt-in (default No); install/upgrade never touch it.
        let delete_data = "RMDir /r \"$LOCALAPPDATA\\Kordwin\"";
        assert_eq!(
            nsi.matches(delete_data).count(),
            1,
            "data delete must exist exactly once"
        );
        let pos_del = nsi.find(delete_data).unwrap();
        let uninstall_pos = nsi.find("Section \"Uninstall\"").unwrap();
        let silent_guard = nsi.find("IfSilent kordwin_keep_data").unwrap();
        let default_no = nsi.find("MB_DEFBUTTON2").unwrap();
        let idno = nsi.find("IDNO kordwin_keep_data").unwrap();
        assert!(
            uninstall_pos < silent_guard
                && silent_guard < default_no
                && default_no < idno
                && idno < pos_del
        );
        // Upgrade step replaces binaries only (Delete kordwin.exe, no data dir).
        let sec_main = &nsi[nsi
            .find("Section \"Kordwin 主程序（必需）\" SecMain")
            .unwrap()..uninstall_pos];
        assert!(sec_main.contains("Delete \"$INSTDIR\\kordwin.exe\""));
        assert!(!sec_main.contains("$LOCALAPPDATA\\Kordwin\""));
        // Installer binary is not signed (no certificate; G3 records SmartScreen).
        assert!(!nsi.contains("!finalize") && !nsi.contains("SignTool"));
        println!("XTASK nsis_contract per_user=1 registry_fields=6 shortcuts=2 silent=/S keep_data_default=1 data_delete_only_uninstall_optin=1 PASS");
    }
}
