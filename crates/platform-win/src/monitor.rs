//! P4-D monitor / DPI adapter.
//!
//! The layout math itself is platform-neutral (`kordwin-ui-kit::layout`); this
//! module wraps the Windows monitor & DPI APIs behind [`MonitorApi`] so the
//! logic is unit-testable on Linux with mocks and the Windows implementation
//! is verified by cross-compilation (real multi-monitor behaviour is a G3
//! manual check).

/// Physical-pixel monitor rectangle in virtual-screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl MonitorRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

/// Snapshot of one display: full bounds, work area (excluding taskbar), DPI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    pub id: isize,
    pub rect: MonitorRect,
    pub work: MonitorRect,
    pub dpi: u32,
    pub primary: bool,
    pub device: String,
}

impl MonitorInfo {
    /// Effective scale factor (1.0 at 96 DPI, clamped to 100%–200%).
    pub fn scale(&self) -> f32 {
        scale_factor_from_dpi(self.dpi)
    }
}

/// OS DPI value → scale factor (96 = 100%), clamped to the P4-D 100%–200% range.
pub fn scale_factor_from_dpi(dpi: u32) -> f32 {
    if dpi == 0 {
        return 1.0;
    }
    (dpi as f32 / 96.0).clamp(1.0, 2.0)
}

/// Find the monitor containing a physical point (falls back to the nearest by
/// area overlap / first monitor when the point is outside all monitors).
pub fn monitor_at_point(monitors: &[MonitorInfo], x: i32, y: i32) -> Option<&MonitorInfo> {
    if let Some(m) = monitors.iter().find(|m| m.rect.contains(x, y)) {
        return Some(m);
    }
    monitors
        .iter()
        .find(|m| m.primary)
        .or_else(|| monitors.first())
}

/// Platform monitor / DPI queries (mockable for tests).
pub trait MonitorApi: Send + Sync {
    fn monitors(&self) -> Vec<MonitorInfo>;
    /// DPI of the monitor hosting `hwnd` (window handle as `isize`).
    fn window_dpi(&self, hwnd: isize) -> Option<u32>;
    fn window_monitor(&self, hwnd: isize) -> Option<MonitorInfo>;
    fn primary(&self) -> Option<MonitorInfo>;
    /// Scale factor of the monitor hosting `hwnd` (None when unavailable).
    fn window_scale_factor(&self, hwnd: isize) -> Option<f32> {
        self.window_dpi(hwnd).map(scale_factor_from_dpi)
    }
}

/// Dev-host / non-Windows implementation: no monitors reported.
#[derive(Default)]
pub struct NullMonitorApi;

impl MonitorApi for NullMonitorApi {
    fn monitors(&self) -> Vec<MonitorInfo> {
        Vec::new()
    }
    fn window_dpi(&self, _hwnd: isize) -> Option<u32> {
        None
    }
    fn window_monitor(&self, _hwnd: isize) -> Option<MonitorInfo> {
        None
    }
    fn primary(&self) -> Option<MonitorInfo> {
        None
    }
}

/// Windows implementation (EnumDisplayMonitors / GetMonitorInfoW /
/// GetDpiForWindow / MonitorFromWindow).
#[cfg(windows)]
pub struct WindowsMonitorApi;

#[cfg(windows)]
mod win_impl {
    use super::{MonitorApi, MonitorInfo, MonitorRect};
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
        MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};

    fn fill_info(hmon: HMONITOR, id: isize) -> Option<MonitorInfo> {
        let mut mi: MONITORINFOEXW = unsafe { core::mem::zeroed() };
        mi.monitorInfo.cbSize = core::mem::size_of::<MONITORINFOEXW>() as u32;
        let ok =
            unsafe { GetMonitorInfoW(hmon, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) };
        if ok == 0 {
            return None;
        }
        let mk = |r: &RECT| MonitorRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        // Effective DPI per monitor (Windows 8.1+); fall back to 96 (100%).
        let mut dx: u32 = 96;
        let mut dy: u32 = 96;
        let hr = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        if hr != 0 || dx == 0 {
            dx = 96;
        }
        let len = mi
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(mi.szDevice.len());
        let device = String::from_utf16_lossy(&mi.szDevice[..len]);
        let primary = (mi.monitorInfo.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY
        Some(MonitorInfo {
            id: id,
            rect: mk(&mi.monitorInfo.rcMonitor),
            work: mk(&mi.monitorInfo.rcWork),
            dpi: dx,
            primary,
            device,
        })
    }

    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _clip: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data as *mut Vec<MonitorInfo>);
        if let Some(info) = fill_info(hmon, hmon as isize) {
            list.push(info);
        }
        1
    }

    impl MonitorApi for super::WindowsMonitorApi {
        fn monitors(&self) -> Vec<MonitorInfo> {
            let mut list: Vec<MonitorInfo> = Vec::new();
            unsafe {
                EnumDisplayMonitors(
                    core::ptr::null_mut(),
                    core::ptr::null(),
                    Some(enum_proc),
                    &mut list as *mut Vec<MonitorInfo> as LPARAM,
                );
            }
            list
        }

        fn window_dpi(&self, hwnd: isize) -> Option<u32> {
            if hwnd == 0 {
                return None;
            }
            let dpi = unsafe { GetDpiForWindow(hwnd as HWND) };
            if dpi == 0 {
                None
            } else {
                Some(dpi)
            }
        }

        fn window_monitor(&self, hwnd: isize) -> Option<MonitorInfo> {
            if hwnd == 0 {
                return None;
            }
            let hmon = unsafe { MonitorFromWindow(hwnd as HWND, MONITOR_DEFAULTTONEAREST) };
            let mut info = fill_info(hmon, hmon as isize)?;
            if let Some(dpi) = self.window_dpi(hwnd) {
                info.dpi = dpi;
            }
            Some(info)
        }

        fn primary(&self) -> Option<MonitorInfo> {
            let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
            fill_info(hmon, hmon as isize)
        }
    }
}

/// Platform monitor API for the current target (Windows impl, Null elsewhere).
pub fn platform_monitor_api() -> Box<dyn MonitorApi> {
    #[cfg(windows)]
    {
        Box::new(WindowsMonitorApi)
    }
    #[cfg(not(windows))]
    {
        Box::new(NullMonitorApi)
    }
}

/// Primary monitor snapshot (None on non-Windows hosts).
pub fn primary_monitor() -> Option<MonitorInfo> {
    platform_monitor_api().primary()
}

/// All monitors snapshot (empty on non-Windows hosts).
pub fn monitors() -> Vec<MonitorInfo> {
    platform_monitor_api().monitors()
}

/// Effective scale factor of the monitor hosting `hwnd`.
pub fn window_scale_factor(hwnd: isize) -> Option<f32> {
    platform_monitor_api().window_scale_factor(hwnd)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockMonitors(Vec<MonitorInfo>);

    impl MonitorApi for MockMonitors {
        fn monitors(&self) -> Vec<MonitorInfo> {
            self.0.clone()
        }
        fn window_dpi(&self, hwnd: isize) -> Option<u32> {
            self.window_monitor(hwnd).map(|m| m.dpi)
        }
        fn window_monitor(&self, hwnd: isize) -> Option<MonitorInfo> {
            // mock: hwnd 1 → primary, 2 → second monitor, others → None
            match hwnd {
                1 => self.0.iter().find(|m| m.primary).cloned(),
                2 => self.0.iter().find(|m| !m.primary).cloned(),
                _ => None,
            }
        }
        fn primary(&self) -> Option<MonitorInfo> {
            self.0.iter().find(|m| m.primary).cloned()
        }
    }

    fn mock_pair() -> MockMonitors {
        MockMonitors(vec![
            MonitorInfo {
                id: 0x100,
                rect: MonitorRect::new(0, 0, 1920, 1080),
                work: MonitorRect::new(0, 0, 1920, 1040),
                dpi: 96,
                primary: true,
                device: "\\\\.\\DISPLAY1".into(),
            },
            MonitorInfo {
                id: 0x200,
                rect: MonitorRect::new(1920, 0, 2560, 1440),
                work: MonitorRect::new(1920, 0, 2560, 1400),
                dpi: 144,
                primary: false,
                device: "\\\\.\\DISPLAY2".into(),
            },
        ])
    }

    #[test]
    fn dpi_to_scale_clamps_to_100_200() {
        assert_eq!(scale_factor_from_dpi(96), 1.0);
        assert_eq!(scale_factor_from_dpi(120), 1.25);
        assert_eq!(scale_factor_from_dpi(144), 1.5);
        assert_eq!(scale_factor_from_dpi(192), 2.0);
        assert_eq!(scale_factor_from_dpi(288), 2.0, "clamped to 200%");
        assert_eq!(scale_factor_from_dpi(72), 1.0, "clamped to 100%");
        assert_eq!(scale_factor_from_dpi(0), 1.0, "unknown dpi fallback");
        println!("R3_MONITOR dpi_scale clamp=PASS 96/120/144/192->1.0/1.25/1.5/2.0");
    }

    #[test]
    fn trait_queries_monitors_primary_and_window_scale() {
        let api = mock_pair();
        let ms = api.monitors();
        assert_eq!(ms.len(), 2);
        let p = api.primary().unwrap();
        assert_eq!(p.device, "\\\\.\\DISPLAY1");
        assert_eq!(p.scale(), 1.0);
        assert_eq!(p.work.h, 1040, "taskbar excluded");
        let w1 = api.window_monitor(1).unwrap();
        let w2 = api.window_monitor(2).unwrap();
        assert_eq!(w2.rect, MonitorRect::new(1920, 0, 2560, 1440));
        assert_eq!(w2.scale(), 1.5);
        assert_eq!(api.window_scale_factor(1), Some(1.0));
        assert_eq!(api.window_scale_factor(2), Some(1.5));
        assert_eq!(api.window_scale_factor(99), None);
        assert!(w1.primary && !w2.primary);
        println!("R3_MONITOR trait mock: monitors=2 primary_scale=1.0 second_scale=1.5 PASS");
    }

    #[test]
    fn monitor_at_point_picks_monitor_under_cursor() {
        let api = mock_pair();
        let ms = api.monitors();
        // Point inside monitor A (left) and B (right).
        assert_eq!(
            monitor_at_point(&ms, 100, 100).unwrap().device,
            "\\\\.\\DISPLAY1"
        );
        assert_eq!(
            monitor_at_point(&ms, 2000, 10).unwrap().device,
            "\\\\.\\DISPLAY2"
        );
        // Boundary belongs to the right monitor (half-open rects).
        assert_eq!(
            monitor_at_point(&ms, 1919, 0).unwrap().device,
            "\\\\.\\DISPLAY1"
        );
        assert_eq!(
            monitor_at_point(&ms, 1920, 0).unwrap().device,
            "\\\\.\\DISPLAY2"
        );
        // Outside all monitors → primary fallback.
        assert_eq!(
            monitor_at_point(&ms, -50, -50).unwrap().device,
            "\\\\.\\DISPLAY1"
        );
        println!("R3_MONITOR monitor_at_point boundaries=PASS");
    }

    #[test]
    fn null_api_is_graceful_on_dev_hosts() {
        let api = NullMonitorApi;
        assert!(api.monitors().is_empty());
        assert!(api.primary().is_none());
        assert!(api.window_monitor(1).is_none());
        assert!(api.window_scale_factor(1).is_none());
        #[cfg(not(windows))]
        {
            assert!(primary_monitor().is_none());
            assert!(window_scale_factor(1).is_none());
        }
    }
}
