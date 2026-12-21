//! Build identifier: short git hash baked into the sidebar/about version label.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let hash = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "nogit".to_string());
    println!("cargo:rustc-env=PEARL_BUILD_ID={hash}");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
}
