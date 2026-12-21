//! P3-F Windows native integrations: tray icon (Shell_NotifyIconW) + global
//! hotkeys (RegisterHotKey + message pump thread). Cross-compile verified;
//! real desktop behaviour is a G2 manual check (清单⑥).

/// Tray menu actions (matches the logical layer in `media_session`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    PlayPause,
    Next,
    Previous,
    Quit,
}

impl TrayAction {
    pub fn from_menu_index(index: u32) -> Option<Self> {
        match index {
            1 => Some(Self::Show),
            2 => Some(Self::PlayPause),
            3 => Some(Self::Next),
            4 => Some(Self::Previous),
            5 => Some(Self::Quit),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Show => "显示主窗口",
            Self::PlayPause => "播放 / 暂停",
            Self::Next => "下一首",
            Self::Previous => "上一首",
            Self::Quit => "退出",
        }
    }
}

/// Global hotkey → action mapping (media keys first, then fallback keys).
pub enum HotkeyAction {
    PlayPause,
    Next,
    Previous,
}

pub fn hotkey_from_vk(vk: u32) -> Option<HotkeyAction> {
    match vk {
        0xB3 => Some(HotkeyAction::PlayPause), // VK_MEDIA_PLAY_PAUSE
        0xB1 => Some(HotkeyAction::Previous),  // VK_MEDIA_PREV_TRACK
        0xB0 => Some(HotkeyAction::Next),      // VK_MEDIA_NEXT_TRACK
        _ => None,
    }
}

/// Win32 constants (kept local — windows-sys re-exports them, but these are
/// stable ABI values used by the message pump).
#[allow(dead_code)]
mod vk {
    pub const WM_HOTKEY: u32 = 0x0312;
    pub const WM_TRAYICON: u32 = 0x8000 + 1; // WM_APP + 1
    pub const VK_MEDIA_PLAY_PAUSE: u32 = 0xB3;
    pub const VK_MEDIA_PREV_TRACK: u32 = 0xB1;
    pub const VK_MEDIA_NEXT_TRACK: u32 = 0xB0;
}

#[cfg(windows)]
mod win {
    use super::{vk, HotkeyAction, TrayAction};
    use anyhow::{anyhow, Result};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, CW_USEDEFAULT, MSG, WM_DESTROY, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    /// Events the pump thread forwards to the UI thread (via a Sender or
    /// channel supplied by the caller).
    #[allow(dead_code)]
    pub type PumpEvent = PumpEventInner;

    pub enum PumpEventInner {
        Hotkey(HotkeyAction),
        Tray(TrayAction),
        Closed,
    }

    /// Register the four media hotkeys on a dedicated message-only window.
    pub fn register_media_hotkeys(hwnd: HWND) -> Result<()> {
        for vk in [
            vk::VK_MEDIA_PLAY_PAUSE,
            vk::VK_MEDIA_PREV_TRACK,
            vk::VK_MEDIA_NEXT_TRACK,
        ] {
            let ok = unsafe { RegisterHotKey(hwnd, vk as i32, 0, vk as u32) };
            if ok == 0 {
                return Err(anyhow!("RegisterHotKey vk={vk:#x} failed"));
            }
        }
        Ok(())
    }

    /// Add the tray icon. `hwnd` receives `WM_TRAYICON` messages.
    pub fn add_tray_icon(hwnd: HWND, tip: &str) -> Result<()> {
        let mut tip_w: Vec<u16> = tip.encode_utf16().collect();
        tip_w.truncate(127);
        tip_w.push(0);
        let mut nid: NOTIFYICONDATAW = unsafe { core::mem::zeroed() };
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = vk::WM_TRAYICON;
        nid.szTip = tip_w.try_into().unwrap_or([0; 128]);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
        if ok == 0 {
            return Err(anyhow!("Shell_NotifyIconW(NIM_ADD) failed"));
        }
        Ok(())
    }

    pub fn remove_tray_icon(hwnd: HWND) {
        let mut nid: NOTIFYICONDATAW = unsafe { core::mem::zeroed() };
        nid.hWnd = hwnd;
        nid.uID = 1;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    /// Spawn the hotkey + tray message pump on a dedicated thread. The hidden
    /// pump window owns both the hotkeys and the tray callback; events are
    /// forwarded to `sender` (a `std::sync::mpsc::Sender<PumpEventInner>`).
    pub fn spawn_pump(
        sender: std::sync::mpsc::Sender<PumpEventInner>,
    ) -> Result<std::thread::JoinHandle<()>> {
        std::thread::Builder::new()
            .name("pearl-tray-hotkey".into())
            .spawn(move || {
                unsafe {
                    let hinstance = GetModuleHandleW(core::ptr::null());
                    let class_name: Vec<u16> = "PearlTrayHotkey\0".encode_utf16().collect();
                    let wc = WNDCLASSW {
                        style: 0,
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinstance,
                        lpszClassName: class_name.as_ptr(),
                        ..core::mem::zeroed()
                    };
                    RegisterClassW(&wc);
                    let hwnd = CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        core::ptr::null_mut(),
                        WS_OVERLAPPEDWINDOW,
                        CW_USEDEFAULT,
                        CW_USEDEFAULT,
                        CW_USEDEFAULT,
                        CW_USEDEFAULT,
                        core::ptr::null_mut(),
                        core::ptr::null_mut(),
                        hinstance,
                        core::ptr::null_mut(),
                    );
                    if hwnd.is_null() {
                        let _ = sender.send(PumpEventInner::Closed);
                        return;
                    }
                    if register_media_hotkeys(hwnd).is_err() {
                        let _ = sender.send(PumpEventInner::Closed);
                        return;
                    }
                    let _ = add_tray_icon(hwnd, "Pearl");
                    // Store the sender in the window user data for wnd_proc.
                    let raw = Box::into_raw(Box::new(sender));
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
                    let mut msg: MSG = core::mem::zeroed();
                    while GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) > 0 {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .map_err(|e| anyhow!("spawn pump: {e}"))
    }

    const GWLP_USERDATA: i32 = -21;

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == super::vk::WM_HOTKEY {
            let sender_slot = GetWindowLongPtrW(hwnd, GWLP_USERDATA)
                as *mut std::sync::mpsc::Sender<PumpEventInner>;
            if let Some(sender) = sender_slot.as_ref() {
                if let Some(action) = super::hotkey_from_vk(wparam as u32) {
                    let _ = sender.send(PumpEventInner::Hotkey(action));
                }
            }
            return 0;
        }
        if msg == super::vk::WM_TRAYICON {
            // lParam = mouse message; left click = show, right click menu is a
            // G2 refinement — map click → Show for now.
            let sender_slot = GetWindowLongPtrW(hwnd, GWLP_USERDATA)
                as *mut std::sync::mpsc::Sender<PumpEventInner>;
            if let Some(sender) = sender_slot.as_ref() {
                let _ = sender.send(PumpEventInner::Tray(TrayAction::Show));
            }
            return 0;
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, PostQuitMessage, SetWindowLongPtrW,
    };
}

#[cfg(windows)]
pub use win::{add_tray_icon, remove_tray_icon, spawn_pump};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_vk_mapping_is_complete() {
        // Media keys are a G2 checklist item — all three must map.
        assert!(matches!(
            hotkey_from_vk(0xB3),
            Some(HotkeyAction::PlayPause)
        ));
        assert!(matches!(hotkey_from_vk(0xB1), Some(HotkeyAction::Previous)));
        assert!(matches!(hotkey_from_vk(0xB0), Some(HotkeyAction::Next)));
        assert!(hotkey_from_vk(0x41).is_none(), "plain keys unmapped");
        println!("HOTKEY vk_map=PASS 3 media keys");
    }

    #[test]
    fn tray_menu_indices_and_labels() {
        assert_eq!(TrayAction::from_menu_index(1), Some(TrayAction::Show));
        assert_eq!(TrayAction::from_menu_index(2), Some(TrayAction::PlayPause));
        assert_eq!(TrayAction::from_menu_index(5), Some(TrayAction::Quit));
        assert_eq!(TrayAction::from_menu_index(9), None);
        assert_eq!(TrayAction::Show.label(), "显示主窗口");
        println!("TRAY menu=PASS 5 actions");
    }
}
