use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rustc-env=APP_STAGE=P9-R10");
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    for f in [
        "packaging/windows/kordwin.rc",
        "packaging/windows/kordwin.ico",
        "packaging/windows/kordwin-tray.ico",
        "packaging/windows/kordwin.manifest",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(f).display());
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        compile_windows_resources(&root);
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(rc) = std::env::var("RC") {
        let p = PathBuf::from(rc);
        if p.is_file() {
            return Some(p);
        }
    }
    for base in [
        std::env::var("ProgramFiles(x86)").ok(),
        std::env::var("ProgramFiles").ok(),
    ]
    .into_iter()
    .flatten()
    {
        let kits = Path::new(&base).join("Windows Kits").join("10").join("bin");
        if let Ok(rd) = std::fs::read_dir(&kits) {
            let mut vers: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            vers.sort();
            vers.reverse();
            let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
                Ok("aarch64") => "arm64",
                Ok("x86") => "x86",
                _ => "x64",
            };
            for v in vers {
                let cand = v.join(arch).join("rc.exe");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    let where_out = Command::new("where.exe").arg("rc.exe").output().ok()?;
    let line = String::from_utf8_lossy(&where_out.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    Some(PathBuf::from(line))
}

fn compile_windows_resources(root: &Path) {
    let rc_file = root.join("packaging/windows/kordwin.rc");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("kordwin.res");
    let rc = find_rc_exe().expect("rc.exe not found (Windows SDK required to embed icons)");
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&out)
        .arg(&rc_file)
        .current_dir(rc_file.parent().unwrap())
        .status()
        .expect("failed to run rc.exe");
    assert!(status.success(), "rc.exe failed embedding {rc_file:?}");
    println!("cargo:rustc-link-arg={}", out.display());
    let manifest = root.join("packaging/windows/kordwin.manifest");
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}
