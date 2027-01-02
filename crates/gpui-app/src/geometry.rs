//! Pure window geometry helpers (unit-testable): visible-screen clamping and
//! physical-to-logical pixel conversion at 100/125/150/200% DPI scales.

pub fn clamp_window_bounds(
    requested: (f32, f32, f32, f32),
    visible: (f32, f32, f32, f32),
) -> (f32, f32, f32, f32) {
    let (rx, ry, rw, rh) = requested;
    let (dx, dy, dw, dh) = visible;
    if dw <= 0.0 || dh <= 0.0 {
        return (rx, ry, rw.max(0.0), rh.max(0.0));
    }
    let min_w = 960.0_f32.min(dw);
    let min_h = 640.0_f32.min(dh);
    let w = rw.clamp(min_w, dw);
    let h = rh.clamp(min_h, dh);
    let x = rx.clamp(dx, (dx + dw - w).max(dx));
    let y = ry.clamp(dy, (dy + dh - h).max(dy));
    (x, y, w, h)
}

pub fn physical_to_logical(px_phys: f32, scale: f32) -> f32 {
    if scale <= 0.0 {
        px_phys
    } else {
        px_phys / scale
    }
}

pub fn persisted_physical_bounds_to_logical(
    bounds_phys: (f32, f32, f32, f32),
    scale: f32,
) -> (f32, f32, f32, f32) {
    (
        physical_to_logical(bounds_phys.0, scale),
        physical_to_logical(bounds_phys.1, scale),
        physical_to_logical(bounds_phys.2, scale),
        physical_to_logical(bounds_phys.3, scale),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_out_of_screen_bounds_into_visible_area() {
        let (x, y, w, h) =
            clamp_window_bounds((-500.0, -400.0, 4000.0, 3000.0), (0.0, 0.0, 1920.0, 1080.0));
        assert_eq!((x, y, w, h), (0.0, 0.0, 1920.0, 1080.0));
    }

    #[test]
    fn respects_minimum_window_size_when_fitting_small_screen() {
        let (_, _, w, h) = clamp_window_bounds((0.0, 0.0, 500.0, 400.0), (0.0, 0.0, 800.0, 600.0));
        assert_eq!((w, h), (800.0, 600.0));
    }

    #[test]
    fn dpi_conversion_at_100_125_150_200_percent() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let logical =
                persisted_physical_bounds_to_logical((1920.0, 1080.0, 1280.0, 800.0), scale);
            assert!((logical.2 * scale - 1280.0).abs() < 0.01);
            assert!((logical.3 * scale - 800.0).abs() < 0.01);
        }
        assert_eq!(physical_to_logical(1920.0, 1.5), 1280.0);
        assert_eq!(physical_to_logical(1920.0, 2.0), 960.0);
    }

    #[test]
    fn negative_origin_multimonitor_clamp() {
        let (x, y, w, h) = clamp_window_bounds(
            (-3000.0, 50.0, 1000.0, 700.0),
            (-1920.0, 0.0, 1920.0, 1040.0),
        );
        assert_eq!((x, y, w, h), (-1920.0, 50.0, 1000.0, 700.0));
    }
}
