//! Build identifier: short git hash baked into the sidebar/About version label.
//!
//! Cargo only re-runs a build script when a `rerun-if-changed` path changes.
//! Watching `.git/HEAD` alone is not enough: a commit on the current branch
//! updates the branch ref file (`.git/refs/heads/<branch>`) while `HEAD` keeps
//! the same `ref: ...` text — so the embedded hash went stale. Watch HEAD,
//! the current branch ref, and packed-refs.
use std::path::{Path, PathBuf};

fn git_dir(manifest_dir: &Path) -> Option<PathBuf> {
    // crates/app → repo root is two levels up.
    let root = manifest_dir.parent()?.parent()?;
    let dot_git = root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    // Worktree / submodule: `.git` is a file containing `gitdir: <path>`.
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let line = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let p = PathBuf::from(line);
    Some(if p.is_absolute() { p } else { root.join(p) })
}

/// Resolve the ref HEAD points at (e.g. `refs/heads/wip/p4-r1`).
fn head_ref(git: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref:")
        .map(|r| r.trim().to_string())
}

/// Read the commit id straight from git files when the `git` binary is absent.
fn hash_from_files(git: &Path, refspec: &str) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(git.join(refspec)) {
        let h = text.trim();
        if !h.is_empty() {
            return Some(h.chars().take(7).collect());
        }
    }
    let packed = std::fs::read_to_string(git.join("packed-refs")).ok()?;
    for line in packed.lines() {
        if line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        if let Some((hash, name)) = line.split_once(' ') {
            if name.trim() == refspec {
                return Some(hash.chars().take(7).collect());
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());

    // Windows resources: application icon (ID 101) + DPI-aware manifest.
    // Compiled with windres from the windows-gnu toolchain and linked only into
    // the `kordwin` binary; Linux dev/test builds are unaffected.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let root = manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| manifest_dir.clone());
        let win_dir = root.join("packaging").join("windows");
        let rc = win_dir.join("kordwin.rc");
        for f in [
            &rc,
            &win_dir.join("kordwin.ico"),
            &win_dir.join("kordwin.manifest"),
        ] {
            println!("cargo:rerun-if-changed={}", f.display());
        }
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
        let obj = out_dir.join("kordwin-res.o");
        let windres = std::env::var("WINDRES").unwrap_or_else(|_| {
            match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
                Ok("aarch64") => "aarch64-w64-mingw32-windres".to_string(),
                Ok("x86") => "i686-w64-mingw32-windres".to_string(),
                _ => "x86_64-w64-mingw32-windres".to_string(),
            }
        });
        let status = std::process::Command::new(&windres)
            .arg(&rc)
            .arg("-I")
            .arg(&win_dir)
            .args(["-O", "coff", "-o"])
            .arg(&obj)
            .status();
        match status {
            Ok(st) if st.success() => {
                println!("cargo:rustc-link-arg-bin=kordwin={}", obj.display());
            }
            Ok(st) => panic!("{windres} failed with status {st}"),
            Err(e) => panic!("failed to run {windres}: {e}"),
        }
    }

    // Re-run on every HEAD/branch/packed-ref change (commits, checkouts, gc).
    if let Some(git) = git_dir(&manifest_dir) {
        println!("cargo:rerun-if-changed={}", git.join("HEAD").display());
        println!(
            "cargo:rerun-if-changed={}",
            git.join("packed-refs").display()
        );
        if let Some(refspec) = head_ref(&git) {
            let ref_path = git.join(&refspec);
            println!("cargo:rerun-if-changed={}", ref_path.display());
            // Also watch the branch directory for new refs (e.g. packed → loose).
            if let Some(parent) = ref_path.parent() {
                println!("cargo:rerun-if-changed={}", parent.display());
            }
        }
        if let Ok(entries) = std::fs::read_dir(git.join("refs/heads")) {
            for e in entries.flatten() {
                println!("cargo:rerun-if-changed={}", e.path().display());
            }
        }
    } else {
        // Fallback for shallow source drops without .git metadata.
        println!("cargo:rerun-if-changed=../../.git/HEAD");
    }

    let git_hash = std::process::Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .current_dir(&manifest_dir)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let hash = git_hash
        .or_else(|| {
            let git = git_dir(&manifest_dir)?;
            let r = head_ref(&git)?;
            hash_from_files(&git, &r)
        })
        .unwrap_or_else(|| "nogit".to_string());
    // Allow CI/packaging to pin an explicit build id (never persisted).
    let hash = std::env::var("KORDWIN_BUILD_ID")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or(hash);
    println!("cargo:rustc-env=KORDWIN_BUILD_ID={hash}");

    // Shared stage source of truth: root APP_STAGE is read by both this build
    // script and desktop/build.gradle.kts so sidecar and UI report the same stage.
    let root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| manifest_dir.clone());
    let stage_file = root.join("APP_STAGE");
    println!("cargo:rerun-if-changed={}", stage_file.display());
    let stage = std::fs::read_to_string(&stage_file)
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "dev".to_string());
    println!("cargo:rustc-env=KORDWIN_APP_STAGE={stage}");
}
