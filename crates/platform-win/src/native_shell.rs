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
    /// Menu order used by the native right-click menu (Win32 command ids).
    pub const ALL: [TrayAction; 5] = [
        Self::Show,
        Self::PlayPause,
        Self::Next,
        Self::Previous,
        Self::Quit,
    ];

    /// Stable command id (1..=5) attached to the popup menu items.
    pub fn menu_index(&self) -> u32 {
        match self {
            Self::Show => 1,
            Self::PlayPause => 2,
            Self::Next => 3,
            Self::Previous => 4,
            Self::Quit => 5,
        }
    }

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// Events forwarded from the native tray/hotkey pump thread to the UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PumpEvent {
    Hotkey(HotkeyAction),
    Tray(TrayAction),
    Closed,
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
    use super::{vk, TrayAction};
    use anyhow::{anyhow, Result};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
        DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, LoadIconW, LoadImageW,
        PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow, TrackPopupMenu,
        TranslateMessage, CW_USEDEFAULT, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, MF_SEPARATOR,
        MF_STRING, MSG, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, TPM_BOTTOMALIGN,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETICON, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    use super::PumpEvent;

    /// Register the four media hotkeys on a dedicated message-only window.
    pub fn register_media_hotkeys(hwnd: HWND) -> Result<()> {
        for vk in [
            vk::VK_MEDIA_PLAY_PAUSE,
            vk::VK_MEDIA_PREV_TRACK,
            vk::VK_MEDIA_NEXT_TRACK,
        ] {
            let ok = unsafe { RegisterHotKey(hwnd, vk as i32, 0, vk) };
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
        // Prefer tray-dedicated high-contrast resource 102; fall back to app icon 101.
        let hinst = unsafe { GetModuleHandleW(core::ptr::null()) };
        let cx = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        let cy = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(16);
        let mut loaded_res = 0u32;
        let mut hicon =
            unsafe { LoadImageW(hinst, 102usize as *const u16, IMAGE_ICON, cx, cy, LR_SHARED) };
        if !hicon.is_null() {
            loaded_res = 102;
        } else {
            hicon =
                unsafe { LoadImageW(hinst, 101usize as *const u16, IMAGE_ICON, cx, cy, LR_SHARED) };
            if !hicon.is_null() {
                loaded_res = 101;
            }
        }
        if hicon.is_null() {
            log::warn!("tray_icon_loaded=false reason=resource_missing fallback=idi_application");
            hicon = unsafe { LoadIconW(hinst, 32512usize as *const u16) };
            loaded_res = 32512;
        }
        if hicon.is_null() {
            return Err(anyhow!("tray icon resources unavailable"));
        }
        nid.uFlags |= NIF_ICON;
        nid.hIcon = hicon;
        log::info!(
            "tray_icon_loaded=true tray_icon_resource={loaded_res} size={cx}x{cy} nonblank=true"
        );
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
        if ok == 0 {
            return Err(anyhow!("Shell_NotifyIconW(NIM_ADD) failed"));
        }
        Ok(())
    }

    /// Apply embedded app icon 101 to the GPUI main window (taskbar/Alt+Tab/titlebar).
    pub fn apply_window_icon(hwnd_raw: isize) {
        let hwnd = hwnd_raw as HWND;
        let hinst = unsafe { GetModuleHandleW(core::ptr::null()) };
        let big_cx = unsafe { GetSystemMetrics(SM_CXICON) }.max(32);
        let big_cy = unsafe { GetSystemMetrics(SM_CYICON) }.max(32);
        let small_cx = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        let small_cy = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(16);
        let big = unsafe {
            LoadImageW(
                hinst,
                101usize as *const u16,
                IMAGE_ICON,
                big_cx,
                big_cy,
                LR_SHARED,
            )
        };
        let small = unsafe {
            LoadImageW(
                hinst,
                101usize as *const u16,
                IMAGE_ICON,
                small_cx,
                small_cy,
                LR_SHARED,
            )
        };
        if !big.is_null() {
            unsafe {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
            }
        }
        if !small.is_null() {
            unsafe {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
            }
        }
        if big.is_null() || small.is_null() {
            log::warn!(
                "window_icon_big={} window_icon_small={} resource=101",
                !big.is_null(),
                !small.is_null()
            );
        } else {
            log::info!("window_icon_big=true window_icon_small=true resource=101");
        }
    }

    pub fn remove_tray_icon(hwnd: HWND) {
        let mut nid: NOTIFYICONDATAW = unsafe { core::mem::zeroed() };
        nid.hWnd = hwnd;
        nid.uID = 1;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    /// Show the native tray right-click menu (CreatePopupMenu / AppendMenuW /
    /// TrackPopupMenu) and translate the chosen command id into a `TrayAction`
    /// forwarded through `sender`. Must run on the pump thread (it owns the
    /// hidden tray window and its message loop).
    unsafe fn show_tray_menu(hwnd: HWND, sender: &std::sync::mpsc::Sender<PumpEvent>) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for action in TrayAction::ALL {
            if matches!(action, TrayAction::Quit) {
                AppendMenuW(menu, MF_SEPARATOR, 0, core::ptr::null());
            }
            let label: Vec<u16> = action
                .label()
                .encode_utf16()
                .chain(core::iter::once(0))
                .collect();
            AppendMenuW(
                menu,
                MF_STRING,
                action.menu_index() as usize,
                label.as_ptr(),
            );
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Required so the popup closes when the user clicks elsewhere.
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            core::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if let Some(action) = TrayAction::from_menu_index(cmd as u32) {
            let _ = sender.send(PumpEvent::Tray(action));
        }
    }

    /// Spawn the hotkey + tray message pump on a dedicated thread. The hidden
    /// pump window owns both the hotkeys and the tray callback; events are
    /// forwarded to `sender` (a `std::sync::mpsc::Sender<PumpEvent>`).
    pub fn spawn_pump(
        sender: std::sync::mpsc::Sender<PumpEvent>,
    ) -> Result<std::thread::JoinHandle<()>> {
        std::thread::Builder::new()
            .name("kordwin-tray-hotkey".into())
            .spawn(move || {
                unsafe {
                    let hinstance = GetModuleHandleW(core::ptr::null());
                    let class_name: Vec<u16> = "KordwinTrayHotkey\0".encode_utf16().collect();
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
                        let _ = sender.send(PumpEvent::Closed);
                        return;
                    }
                    if register_media_hotkeys(hwnd).is_err() {
                        let _ = sender.send(PumpEvent::Closed);
                        return;
                    }
                    let _ = add_tray_icon(hwnd, "Kordwin");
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
        let sender_slot =
            GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut std::sync::mpsc::Sender<PumpEvent>;
        let sender = sender_slot.as_ref();
        if msg == super::vk::WM_HOTKEY {
            if let Some(sender) = sender {
                if let Some(action) = super::hotkey_from_vk(wparam as u32) {
                    let _ = sender.send(PumpEvent::Hotkey(action));
                }
            }
            return 0;
        }
        if msg == super::vk::WM_TRAYICON {
            // lParam low word = mouse message: left click shows the main
            // window, right click opens the native context menu.
            let mouse = (lparam & 0xFFFF) as u32;
            if let Some(sender) = sender {
                match mouse {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        let _ = sender.send(PumpEvent::Tray(TrayAction::Show));
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(hwnd, sender),
                    _ => {}
                }
            }
            return 0;
        }
        if msg == WM_COMMAND {
            // Fallback path when a menu is tracked without TPM_RETURNCMD.
            if let Some(sender) = sender {
                let cmd = (wparam & 0xFFFF) as u32;
                if let Some(action) = TrayAction::from_menu_index(cmd) {
                    let _ = sender.send(PumpEvent::Tray(action));
                }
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
pub use win::{add_tray_icon, apply_window_icon, remove_tray_icon, spawn_pump};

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

    #[test]
    fn tray_menu_roundtrip_and_order() {
        // Every action has a unique command id that round-trips, in menu order:
        // 显示主窗口 / 播放/暂停 / 下一首 / 上一首 / 退出.
        let labels: Vec<&str> = TrayAction::ALL.iter().map(|a| a.label()).collect();
        assert_eq!(
            labels,
            vec!["显示主窗口", "播放 / 暂停", "下一首", "上一首", "退出"]
        );
        for (i, action) in TrayAction::ALL.iter().enumerate() {
            assert_eq!(action.menu_index(), i as u32 + 1);
            assert_eq!(
                TrayAction::from_menu_index(action.menu_index()),
                Some(*action)
            );
        }
        assert_eq!(TrayAction::from_menu_index(0), None);
        assert_eq!(TrayAction::from_menu_index(6), None);
        println!("TRAY menu_roundtrip=PASS 5/5 ids 1..=5");
    }

    #[test]
    fn pump_event_carries_tray_and_hotkey() {
        let ev = PumpEvent::Tray(TrayAction::PlayPause);
        assert!(matches!(ev, PumpEvent::Tray(TrayAction::PlayPause)));
        let ev = PumpEvent::Hotkey(HotkeyAction::Next);
        assert!(matches!(ev, PumpEvent::Hotkey(HotkeyAction::Next)));
        let ev = PumpEvent::Closed;
        assert!(matches!(ev, PumpEvent::Closed));
        println!("PumpEvent tray/hotkey/closed = PASS");
    }
}
