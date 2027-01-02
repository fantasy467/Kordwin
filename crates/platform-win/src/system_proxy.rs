//! System proxy adapters. Linux/dev uses environment variables; Windows reads
//! `HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings`
//! (ProxyEnable / ProxyServer / ProxyOverride / AutoConfigURL) and evaluates PAC via
//! `WinHttpGetProxyForUrl`. Windows code is cross-compiled in the sandbox, not run here.

use kordwin_proxy::SystemProxySnapshot;

#[cfg(not(windows))]
pub fn platform_snapshot() -> SystemProxySnapshot {
    SystemProxySnapshot::from_env()
}

#[cfg(windows)]
pub fn platform_snapshot() -> SystemProxySnapshot {
    imp::read_registry_snapshot()
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpGetProxyForUrl, WinHttpOpen,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_AUTOPROXY_CONFIG_URL,
        WINHTTP_AUTOPROXY_OPTIONS, WINHTTP_PROXY_INFO,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_SZ,
    };

    const INTERNET_SETTINGS: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        unsafe {
            while *ptr.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
        }
    }

    struct RegKey(HKEY);

    impl Drop for RegKey {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn open_settings() -> Option<RegKey> {
        let sub = wide(INTERNET_SETTINGS);
        let mut key: HKEY = null_mut();
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut key) };
        if rc == 0 {
            Some(RegKey(key))
        } else {
            None
        }
    }

    fn query_string(key: &RegKey, name: &str) -> Option<String> {
        let name_w = wide(name);
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name_w.as_ptr(),
                null_mut(),
                &mut ty,
                null_mut(),
                &mut size,
            )
        };
        if rc != 0 || size == 0 || ty != REG_SZ {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name_w.as_ptr(),
                null_mut(),
                &mut ty,
                buf.as_mut_ptr(),
                &mut size,
            )
        };
        if rc != 0 {
            return None;
        }
        let w: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let s = from_wide(w.as_ptr());
        Some(s.trim().to_string()).filter(|s| !s.is_empty())
    }

    fn query_dword(key: &RegKey, name: &str) -> Option<u32> {
        let name_w = wide(name);
        let mut value: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let mut ty: u32 = 0;
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name_w.as_ptr(),
                null_mut(),
                &mut ty,
                &mut value as *mut u32 as *mut u8,
                &mut size,
            )
        };
        (rc == 0 && ty == REG_DWORD).then_some(value)
    }

    /// Evaluate a PAC file URL for a target URL via WinHTTP.
    pub fn winhttp_get_proxy_for_url(pac_url: &str, target_url: &str) -> Option<String> {
        let agent = wide("Kordwin");
        let session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null_mut(),
                null_mut(),
                0,
            )
        };
        if session.is_null() {
            return None;
        }
        let pac_w = wide(pac_url);
        let target_w = wide(target_url);
        let mut opts = WINHTTP_AUTOPROXY_OPTIONS {
            dwFlags: WINHTTP_AUTOPROXY_CONFIG_URL,
            dwAutoDetectFlags: 0,
            lpszAutoConfigUrl: pac_w.as_ptr(),
            lpvReserved: null_mut(),
            dwReserved: 0,
            fAutoLogonIfChallenged: 1,
        };
        let mut info = WINHTTP_PROXY_INFO {
            dwAccessType: 0,
            lpszProxy: null_mut(),
            lpszProxyBypass: null_mut(),
        };
        let ok = unsafe { WinHttpGetProxyForUrl(session, target_w.as_ptr(), &mut opts, &mut info) };
        let mut proxy = None;
        if ok != 0 {
            let s = from_wide(info.lpszProxy);
            if !s.is_empty() {
                proxy = Some(s);
            }
        }
        if !info.lpszProxy.is_null() {
            unsafe {
                GlobalFree(info.lpszProxy as *mut std::ffi::c_void);
            }
        }
        if !info.lpszProxyBypass.is_null() {
            unsafe {
                GlobalFree(info.lpszProxyBypass as *mut std::ffi::c_void);
            }
        }
        unsafe {
            WinHttpCloseHandle(session);
        }
        if ok == 0 {
            let _ = unsafe { GetLastError() };
        }
        proxy
    }

    fn parse_proxy_server(raw: &str) -> (Option<String>, Option<String>) {
        let raw = raw.trim();
        if raw.is_empty() {
            return (None, None);
        }
        if raw.contains('=') {
            let mut http = None;
            let mut https = None;
            for part in raw.split(';') {
                if let Some((k, v)) = part.split_once('=') {
                    let v = v.trim();
                    if v.is_empty() {
                        continue;
                    }
                    let url = with_scheme(v);
                    match k.trim().to_ascii_lowercase().as_str() {
                        "http" => http = Some(url),
                        "https" => https = Some(url),
                        "socks" => {
                            if http.is_none() {
                                http = Some(v.to_string());
                            }
                            if https.is_none() {
                                https = Some(v.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
            (http, https)
        } else {
            let u = with_scheme(raw);
            (Some(u.clone()), Some(u))
        }
    }

    fn with_scheme(v: &str) -> String {
        if v.contains("://") {
            v.to_string()
        } else {
            format!("http://{v}")
        }
    }

    pub fn read_registry_snapshot() -> SystemProxySnapshot {
        let mut snap = SystemProxySnapshot::default();
        let Some(key) = open_settings() else {
            return snap;
        };
        let enabled = query_dword(&key, "ProxyEnable").unwrap_or(0) != 0;
        let server = query_string(&key, "ProxyServer");
        let pac = query_string(&key, "AutoConfigURL");
        let bypass = query_string(&key, "ProxyOverride").unwrap_or_default();
        snap.no_proxy = bypass
            .split(';')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "<local>")
            .collect();
        if enabled {
            if let Some(s) = server.as_deref() {
                let (http, https) = parse_proxy_server(s);
                snap.http_proxy = http;
                snap.https_proxy = https;
            }
        }
        // PAC takes effect for the HTTPS music endpoint when static proxy is absent.
        if snap.https_proxy.is_none() {
            if let Some(pac_url) = pac.as_deref() {
                if let Some(p) = winhttp_get_proxy_for_url(pac_url, "https://music.youtube.com/") {
                    snap.https_proxy = Some(with_scheme(&p));
                }
            }
        }
        snap
    }
}
