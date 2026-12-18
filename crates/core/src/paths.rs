use std::path::PathBuf;

/// Pure resolver for Pearl's per-user data directory.
///
/// Priority (D13 / 01-P1 §全局约束 6):
/// 1. `PEARL_DATA_DIR` (non-empty)
/// 2. Windows: `%LOCALAPPDATA%\Pearl`
/// 3. `$XDG_DATA_HOME/pearl`
/// 4. `$HOME/.local/share/pearl`
pub fn resolve_data_dir(
    env_override: Option<&str>,
    local_app_data: Option<&str>,
    xdg_data_home: Option<&str>,
    home: Option<&str>,
    is_windows: bool,
) -> PathBuf {
    if let Some(v) = env_override.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(v);
    }
    if is_windows {
        if let Some(v) = local_app_data.map(str::trim).filter(|s| !s.is_empty()) {
            return PathBuf::from(v).join("Pearl");
        }
    }
    if let Some(v) = xdg_data_home.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(v).join("pearl");
    }
    if let Some(v) = home.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(v).join(".local").join("share").join("pearl");
    }
    PathBuf::from("pearl-data")
}

/// Resolve the data directory for the current process environment.
pub fn data_dir() -> PathBuf {
    let env_override = std::env::var("PEARL_DATA_DIR").ok();
    let local = std::env::var("LOCALAPPDATA").ok();
    let xdg = std::env::var("XDG_DATA_HOME").ok();
    let home = std::env::var("HOME").ok();
    resolve_data_dir(
        env_override.as_deref(),
        local.as_deref(),
        xdg.as_deref(),
        home.as_deref(),
        cfg!(windows),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_override_wins_everywhere() {
        let p = resolve_data_dir(
            Some("/tmp/pearl-test"),
            Some(r"C:\Users\a\AppData\Local"),
            Some("/xdg"),
            Some("/home/a"),
            true,
        );
        assert_eq!(p, PathBuf::from("/tmp/pearl-test"));
    }

    #[test]
    fn windows_uses_localappdata() {
        let p = resolve_data_dir(
            None,
            Some(r"C:\Users\a\AppData\Local"),
            Some("/xdg"),
            Some("/home/a"),
            true,
        );
        assert_eq!(p, PathBuf::from(r"C:\Users\a\AppData\Local").join("Pearl"));
    }

    #[test]
    fn linux_uses_xdg_when_present() {
        let p = resolve_data_dir(
            None,
            Some(r"C:\ignored"),
            Some("/xdg"),
            Some("/home/a"),
            false,
        );
        assert_eq!(p, PathBuf::from("/xdg").join("pearl"));
    }

    #[test]
    fn linux_falls_back_to_home() {
        let p = resolve_data_dir(None, Some(r"C:\ignored"), None, Some("/home/a"), false);
        assert_eq!(p, PathBuf::from("/home/a/.local/share/pearl"));
    }

    #[test]
    fn blank_override_is_ignored() {
        let p = resolve_data_dir(Some("   "), None, None, Some("/home/a"), false);
        assert_eq!(p, PathBuf::from("/home/a/.local/share/pearl"));
    }
}
