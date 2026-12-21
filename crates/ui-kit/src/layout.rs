//! P4-D multi-monitor & DPI layout math — platform-neutral pure functions.
//!
//! egui lays out in logical points and multiplies by `pixels_per_point`
//! (scale factor). These helpers cover the parts that are *not* automatic:
//!   1. DPI scale clamp (100%–200%) and logical/physical conversion.
//!   2. Initial window + minimum logical size from the primary monitor's
//!      physical work area and DPI (so a 200% display never gets an oversized
//!      minimum window).
//!   3. Re-anchoring a window rect when it moves across monitors with
//!      different scale factors (drag / restore / maximize): the rect is
//!      converted into the target monitor's local logical space and clamped
//!      so the window always stays fully visible ("不错位").
//!
//! The Windows monitor/DPI APIs live behind a trait in `kordwin-platform-win`
//! (`monitor::MonitorApi`); this module only consumes plain rectangles/numbers.

/// DPI scale steps covered by P4-D acceptance (100% / 125% / 150% / 200%).
pub const DPI_SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
pub const DPI_MIN: f32 = 1.0;
pub const DPI_MAX: f32 = 2.0;
/// Smallest usable logical window floor (may shrink further on tiny monitors).
pub const MIN_LOGICAL_FLOOR: Size2 = Size2 { w: 480.0, h: 360.0 };
/// Fallback minimum logical size when monitor info is unknown.
pub const MIN_LOGICAL_DEFAULT: Size2 = Size2 { w: 960.0, h: 600.0 };
/// Default logical window size.
pub const DEFAULT_LOGICAL: Size2 = Size2 {
    w: 1280.0,
    h: 800.0,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size2 {
    pub w: f32,
    pub h: f32,
}

impl Size2 {
    pub const fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }
}

/// Physical-pixel rectangle in global desktop coordinates (top-left origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect2 {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn size(&self) -> Size2 {
        Size2::new(self.w, self.h)
    }
    pub fn contains_point(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
}

/// Logical window rect in the target monitor's local logical coordinate space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl LogicalRect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn size(&self) -> Size2 {
        Size2::new(self.w, self.h)
    }
}

/// Clamp a DPI scale factor into the supported 100%–200% range.
/// Non-finite or non-positive values fall back to 100%.
pub fn clamp_dpi_scale(scale: f32) -> f32 {
    if !scale.is_finite() || scale <= 0.0 {
        return DPI_MIN;
    }
    scale.clamp(DPI_MIN, DPI_MAX)
}

/// Logical points → physical pixels at `ppp`.
pub fn logical_to_physical(px: f32, ppp: f32) -> f32 {
    px * clamp_dpi_scale(ppp)
}

/// Physical pixels → logical points at `ppp`.
pub fn physical_to_logical(px: f32, ppp: f32) -> f32 {
    px / clamp_dpi_scale(ppp)
}

/// Convert an OS DPI value (96 = 100%) into a clamped scale factor.
pub fn scale_from_dpi(dpi: u32) -> f32 {
    if dpi == 0 {
        DPI_MIN
    } else {
        clamp_dpi_scale(dpi as f32 / 96.0)
    }
}

/// Initial *logical* window size and minimum size for a monitor whose work
/// area is `work_physical` at `dpi_scale`.
///
/// The returned inner size is `desired` scaled down to fit the work area; the
/// minimum is the default minimum clamped into the inner size and to the
/// logical floor, so small logical areas (e.g. 1280×800 @ 200% = 640×400) still
/// get a minimum that fits on screen.
pub fn initial_window_logical(
    desired: Size2,
    work_physical: Size2,
    dpi_scale: f32,
) -> (Size2, Size2) {
    let s = clamp_dpi_scale(dpi_scale);

    fn axis(want: f32, avail: f32, floor_max: f32, default_min: f32) -> (f32, f32) {
        let avail = if avail.is_finite() && avail > 0.0 {
            avail
        } else {
            want.max(default_min)
        };
        let floor = floor_max.min(avail);
        let inner = want.min(avail).max(floor);
        let min = default_min.min(inner).max(floor);
        (inner, min)
    }

    let (w, min_w) = axis(
        desired.w,
        work_physical.w / s,
        MIN_LOGICAL_FLOOR.w,
        MIN_LOGICAL_DEFAULT.w,
    );
    let (h, min_h) = axis(
        desired.h,
        work_physical.h / s,
        MIN_LOGICAL_FLOOR.h,
        MIN_LOGICAL_DEFAULT.h,
    );
    (Size2::new(w, h), Size2::new(min_w, min_h))
}

/// Re-anchor a physical window rect onto a target monitor after a drag across
/// monitors or a DPI change. The window keeps its physical size if it fits;
/// otherwise it is clamped to the monitor's logical work area. Position is
/// clamped so the window stays fully inside the target monitor (logical ≥ 0
/// and right/bottom ≤ work area).
pub fn restore_rect_on_monitor(
    window_phys: Rect2,
    target_work_phys: Rect2,
    target_ppp: f32,
) -> LogicalRect {
    let s = clamp_dpi_scale(target_ppp);
    let work_w = (target_work_phys.w / s).max(MIN_LOGICAL_FLOOR.w.min(target_work_phys.w / s));
    let work_h = (target_work_phys.h / s).max(MIN_LOGICAL_FLOOR.h.min(target_work_phys.h / s));
    let raw_x = (window_phys.x - target_work_phys.x) / s;
    let raw_y = (window_phys.y - target_work_phys.y) / s;
    let raw_w = window_phys.w / s;
    let raw_h = window_phys.h / s;
    // Keep at least the floor size, never larger than the work area.
    let w = raw_w.min(work_w).max(MIN_LOGICAL_FLOOR.w.min(work_w));
    let h = raw_h.min(work_h).max(MIN_LOGICAL_FLOOR.h.min(work_h));
    let x = raw_x.clamp(0.0, (work_w - w).max(0.0));
    let y = raw_y.clamp(0.0, (work_h - h).max(0.0));
    LogicalRect { x, y, w, h }
}

/// Logical size when the window is maximized on a monitor.
pub fn maximized_logical(work_physical: Size2, dpi_scale: f32) -> Size2 {
    let s = clamp_dpi_scale(dpi_scale);
    Size2::new(work_physical.w / s, work_physical.h / s)
}

/// True when `rect` covers the monitor work area (within `eps` logical px) —
/// used to detect "maximized" after a resize / monitor change.
pub fn covers_work_area(rect: LogicalRect, work_physical: Size2, dpi_scale: f32, eps: f32) -> bool {
    let m = maximized_logical(work_physical, dpi_scale);
    (rect.w - m.w).abs() <= eps
        && (rect.h - m.h).abs() <= eps
        && rect.x.abs() <= eps
        && rect.y.abs() <= eps
}

/// True when the logical rect lies fully inside logical bounds [0,bounds].
pub fn rect_within_bounds(r: LogicalRect, bounds: Size2, eps: f32) -> bool {
    r.x >= -eps && r.y >= -eps && r.right() <= bounds.w + eps && r.bottom() <= bounds.h + eps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_scale_clamps_and_roundtrips() {
        assert_eq!(clamp_dpi_scale(1.0), 1.0);
        assert_eq!(clamp_dpi_scale(1.25), 1.25);
        assert_eq!(clamp_dpi_scale(0.5), 1.0);
        assert_eq!(clamp_dpi_scale(3.0), 2.0);
        assert_eq!(clamp_dpi_scale(f32::NAN), 1.0);
        assert_eq!(clamp_dpi_scale(0.0), 1.0);
        assert_eq!(scale_from_dpi(96), 1.0);
        assert_eq!(scale_from_dpi(120), 1.25);
        assert_eq!(scale_from_dpi(144), 1.5);
        assert_eq!(scale_from_dpi(192), 2.0);
        assert_eq!(scale_from_dpi(0), 1.0);
        for ppp in DPI_SCALES {
            for px in [1.0_f32, 37.5, 960.0, 1280.0] {
                let phys = logical_to_physical(px, ppp);
                let back = physical_to_logical(phys, ppp);
                assert!((back - px).abs() < 1e-3, "roundtrip px={px} ppp={ppp}");
            }
        }
        println!("R3_DPI scales={DPI_SCALES:?} roundtrip=PASS");
    }

    #[test]
    fn initial_window_fits_every_monitor_and_dpi() {
        let monitors = [
            (Size2::new(1280.0, 720.0), 1.0),
            (Size2::new(1920.0, 1040.0), 1.0),
            (Size2::new(1920.0, 1040.0), 1.25),
            (Size2::new(1920.0, 1040.0), 1.5),
            (Size2::new(1920.0, 1040.0), 2.0),
            (Size2::new(2560.0, 1400.0), 1.5),
            (Size2::new(2560.0, 1400.0), 2.0),
            (Size2::new(3840.0, 2120.0), 2.0),
        ];
        for (work, ppp) in monitors {
            let (inner, min) = initial_window_logical(DEFAULT_LOGICAL, work, ppp);
            let avail = maximized_logical(work, ppp);
            assert!(
                inner.w <= avail.w + 0.01 && inner.h <= avail.h + 0.01,
                "inner {inner:?} > avail {avail:?} @{ppp}"
            );
            assert!(
                min.w <= inner.w + 0.01 && min.h <= inner.h + 0.01,
                "min {min:?} > inner {inner:?}"
            );
            assert!(min.w > 0.0 && min.h > 0.0);
            // 1280x800 @100% on a 1920 monitor keeps the default size.
            if ppp == 1.0 && work.w >= 1920.0 {
                assert_eq!(inner, DEFAULT_LOGICAL);
            }
        }
        // 200% on 1280×720 work: logical work = 640×360 → inner & min both fit.
        let (inner, min) = initial_window_logical(DEFAULT_LOGICAL, Size2::new(1280.0, 720.0), 2.0);
        assert_eq!(inner, Size2::new(640.0, 360.0));
        assert_eq!(min, Size2::new(640.0, 360.0));
        // 150% on 1920×1080 (work 1920×1040): logical 1280×693 → inner 1280×693, min 960×600.
        let (inner, min) = initial_window_logical(DEFAULT_LOGICAL, Size2::new(1920.0, 1040.0), 1.5);
        assert_eq!(inner, Size2::new(1280.0, 693.3333));
        assert_eq!(min, Size2::new(960.0, 600.0));
        println!("R3_DPI initial_fit cases=8 PASS");
    }

    #[test]
    fn restore_rect_across_monitors_never_goes_offscreen() {
        // Monitor A: 1920×1080 @100% at x=0; Monitor B: 2560×1440 @150% at x=1920.
        let mon_a = Rect2::new(0.0, 0.0, 1920.0, 1040.0);
        let mon_b = Rect2::new(1920.0, 0.0, 2560.0, 1400.0);
        // Window sits near the right edge of A (physical 1280×800 at x=600).
        let win = Rect2::new(600.0, 100.0, 1280.0, 800.0);
        assert!(mon_a.contains_point(win.x + 10.0, win.y + 10.0));
        // Dragged onto B (even if still mostly on A, e.g. x=1800).
        for shifted_x in [1800.0_f32, 1920.0, 2400.0, 4200.0] {
            let w = Rect2::new(shifted_x, 120.0, 1280.0, 800.0);
            let r = restore_rect_on_monitor(w, mon_b, 1.5);
            let bounds = maximized_logical(mon_b.size(), 1.5); // 1706.67 × 933.33
            assert!(
                rect_within_bounds(r, bounds, 0.01),
                "offscreen {r:?} bounds {bounds:?} x={shifted_x}"
            );
            assert!(r.w >= MIN_LOGICAL_FLOOR.w.min(bounds.w) - 0.01);
            assert!(r.h >= MIN_LOGICAL_FLOOR.h.min(bounds.h) - 0.01);
        }
        // A window larger than B's logical area is clamped to fit.
        let huge = Rect2::new(1930.0, 0.0, 3000.0, 1800.0);
        let r = restore_rect_on_monitor(huge, mon_b, 1.5);
        let bounds = maximized_logical(mon_b.size(), 1.5);
        assert!(rect_within_bounds(r, bounds, 0.01));
        assert!((r.w - bounds.w).abs() < 0.01 && (r.h - bounds.h).abs() < 0.01);
        // Moving B → A at 100% keeps the same physical size in logical points.
        let b_win = Rect2::new(2100.0, 200.0, 1200.0, 750.0);
        let back = restore_rect_on_monitor(b_win, mon_a, 1.0);
        assert_eq!(back.size(), Size2::new(1200.0, 750.0));
        assert!(rect_within_bounds(
            back,
            maximized_logical(mon_a.size(), 1.0),
            0.01
        ));
        println!("R3_DPI restore_monitor_cross=PASS offscreen=0");
    }

    #[test]
    fn maximize_and_drag_down_keep_bounds() {
        let work = Rect2::new(0.0, 0.0, 2560.0, 1400.0);
        for (i, ppp) in DPI_SCALES.into_iter().enumerate() {
            let m = maximized_logical(work.size(), ppp);
            let max_rect = LogicalRect {
                x: 0.0,
                y: 0.0,
                w: m.w,
                h: m.h,
            };
            assert!(covers_work_area(max_rect, work.size(), ppp, 0.01));
            assert!(rect_within_bounds(max_rect, m, 0.01));
            // Restore (downsize) to a floating window then re-maximize: both fit.
            let floating_phys = Rect2::new((100 * (i + 1)) as f32, 80.0, 1600.0, 900.0);
            let fl = restore_rect_on_monitor(floating_phys, work, ppp);
            assert!(
                rect_within_bounds(fl, m, 0.01),
                "ppp={ppp} fl={fl:?} m={m:?}"
            );
            assert!(!covers_work_area(fl, work.size(), ppp, 1.0));
            let re_max = LogicalRect {
                x: 0.0,
                y: 0.0,
                w: m.w,
                h: m.h,
            };
            assert!(covers_work_area(re_max, work.size(), ppp, 0.01));
        }
        println!("R3_DPI maximize_drag_restore scales=4 PASS");
    }
}
