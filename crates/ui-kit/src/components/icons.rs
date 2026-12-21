//! Vector icon set painted with egui's Painter (no icon font or bitmap assets).

use egui::epaint::PathShape;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Home,
    Explore,
    Library,
    Search,
    Settings,
    Play,
    Pause,
    Next,
    Prev,
    Queue,
    Volume,
    Shuffle,
    Repeat,
    Plus,
    Check,
    ChevronDown,
    Close,
    Heart,
    Sliders,
    Download,
    Import,
    Palette,
    Sparkle,
}

/// Paint a centered stroke-based icon inside `rect`.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, stroke_width: f32) {
    let side = rect.width().min(rect.height());
    if side <= 1.0 {
        return;
    }
    let r = Rect::from_center_size(rect.center(), Vec2::splat(side * 0.68));
    let p = |x: f32, y: f32| Pos2::new(r.min.x + x * r.width(), r.min.y + y * r.height());
    let stroke = Stroke::new(stroke_width, color);
    let line = |pts: Vec<Pos2>| {
        painter.add(Shape::line(pts, stroke));
    };
    let fill_poly = |pts: Vec<Pos2>| {
        painter.add(Shape::Path(PathShape::convex_polygon(
            pts,
            color,
            Stroke::NONE,
        )));
    };
    let circle = |c: Pos2, radius: f32| {
        painter.circle_stroke(c, radius, stroke);
    };
    match icon {
        Icon::Home => {
            line(vec![p(0.08, 0.48), p(0.5, 0.1), p(0.92, 0.48)]);
            line(vec![p(0.2, 0.44), p(0.2, 0.9), p(0.8, 0.9), p(0.8, 0.44)]);
            line(vec![
                p(0.42, 0.9),
                p(0.42, 0.62),
                p(0.58, 0.62),
                p(0.58, 0.9),
            ]);
        }
        Icon::Explore => {
            circle(r.center(), r.width() * 0.42);
            fill_poly(vec![
                p(0.68, 0.3),
                p(0.56, 0.56),
                p(0.32, 0.7),
                p(0.44, 0.44),
            ]);
        }
        Icon::Library => {
            for x in [0.18, 0.4, 0.62, 0.82] {
                line(vec![p(x, 0.16), p(x, 0.86)]);
            }
            line(vec![
                p(0.74, 0.2),
                p(0.9, 0.16),
                p(0.9, 0.84),
                p(0.74, 0.86),
            ]);
        }
        Icon::Search => {
            circle(p(0.43, 0.43), r.width() * 0.28);
            line(vec![p(0.64, 0.64), p(0.88, 0.88)]);
        }
        Icon::Settings => {
            circle(r.center(), r.width() * 0.18);
            circle(r.center(), r.width() * 0.38);
            for i in 0..8 {
                let a = std::f32::consts::TAU * (i as f32) / 8.0;
                let c = r.center();
                let d = Vec2::new(a.cos(), a.sin()) * (r.width() * 0.36);
                let e = Vec2::new(a.cos(), a.sin()) * (r.width() * 0.5);
                line(vec![c + d, c + e]);
            }
        }
        Icon::Play => fill_poly(vec![p(0.28, 0.12), p(0.9, 0.5), p(0.28, 0.88)]),
        Icon::Pause => {
            painter.rect_filled(Rect::from_min_max(p(0.2, 0.12), p(0.4, 0.88)), 2.0, color);
            painter.rect_filled(Rect::from_min_max(p(0.6, 0.12), p(0.8, 0.88)), 2.0, color);
        }
        Icon::Next => {
            fill_poly(vec![p(0.12, 0.14), p(0.62, 0.5), p(0.12, 0.86)]);
            line(vec![p(0.82, 0.14), p(0.82, 0.86)]);
        }
        Icon::Prev => {
            fill_poly(vec![p(0.88, 0.14), p(0.38, 0.5), p(0.88, 0.86)]);
            line(vec![p(0.18, 0.14), p(0.18, 0.86)]);
        }
        Icon::Queue => {
            for y in [0.22, 0.5, 0.78] {
                line(vec![p(0.16, y), p(0.56, y)]);
                fill_poly(vec![p(0.74, y - 0.09), p(0.9, y), p(0.74, y + 0.09)]);
            }
        }
        Icon::Volume => {
            fill_poly(vec![
                p(0.12, 0.38),
                p(0.32, 0.38),
                p(0.55, 0.14),
                p(0.55, 0.86),
                p(0.32, 0.62),
                p(0.12, 0.62),
            ]);
            circle(p(0.55, 0.5), r.width() * 0.28);
            circle(p(0.55, 0.5), r.width() * 0.48);
        }
        Icon::Shuffle => {
            line(vec![
                p(0.1, 0.28),
                p(0.3, 0.28),
                p(0.68, 0.72),
                p(0.88, 0.72),
            ]);
            line(vec![
                p(0.1, 0.72),
                p(0.3, 0.72),
                p(0.68, 0.28),
                p(0.88, 0.28),
            ]);
            line(vec![p(0.76, 0.16), p(0.9, 0.28), p(0.76, 0.4)]);
            line(vec![p(0.76, 0.6), p(0.9, 0.72), p(0.76, 0.84)]);
        }
        Icon::Repeat => {
            line(vec![
                p(0.16, 0.34),
                p(0.28, 0.2),
                p(0.76, 0.2),
                p(0.88, 0.34),
            ]);
            line(vec![p(0.88, 0.34), p(0.88, 0.48)]);
            line(vec![
                p(0.84, 0.66),
                p(0.72, 0.8),
                p(0.24, 0.8),
                p(0.12, 0.66),
            ]);
            line(vec![p(0.12, 0.66), p(0.12, 0.52)]);
            line(vec![p(0.72, 0.1), p(0.86, 0.2), p(0.72, 0.32)]);
            line(vec![p(0.28, 0.9), p(0.14, 0.8), p(0.28, 0.68)]);
        }
        Icon::Plus => {
            line(vec![p(0.5, 0.16), p(0.5, 0.84)]);
            line(vec![p(0.16, 0.5), p(0.84, 0.5)]);
        }
        Icon::Check => {
            line(vec![p(0.14, 0.52), p(0.4, 0.78), p(0.88, 0.22)]);
        }
        Icon::ChevronDown => {
            line(vec![p(0.2, 0.34), p(0.5, 0.68), p(0.8, 0.34)]);
        }
        Icon::Close => {
            line(vec![p(0.2, 0.2), p(0.8, 0.8)]);
            line(vec![p(0.8, 0.2), p(0.2, 0.8)]);
        }
        Icon::Heart => {
            let mut pts = Vec::with_capacity(24);
            for i in 0..24 {
                let t = std::f32::consts::TAU * (i as f32) / 24.0;
                let x = 16.0 * t.sin().powi(3);
                let y = -(13.0 * t.cos()
                    - 5.0 * (2.0 * t).cos()
                    - 2.0 * (3.0 * t).cos()
                    - (4.0 * t).cos());
                pts.push(p(0.5 + x / 34.0, 0.5 + y / 34.0));
            }
            painter.add(Shape::Path(PathShape::convex_polygon(
                pts,
                color,
                Stroke::NONE,
            )));
        }
        Icon::Sliders => {
            for (y, x) in [(0.26, 0.34), (0.5, 0.66), (0.74, 0.42)] {
                line(vec![p(0.12, y), p(0.88, y)]);
                painter.circle_filled(p(x, y), r.width() * 0.09, color);
            }
        }
        Icon::Download => {
            line(vec![p(0.5, 0.14), p(0.5, 0.64)]);
            line(vec![p(0.28, 0.44), p(0.5, 0.66), p(0.72, 0.44)]);
            line(vec![p(0.16, 0.84), p(0.84, 0.84)]);
        }
        Icon::Import => {
            line(vec![p(0.5, 0.14), p(0.5, 0.62)]);
            line(vec![p(0.28, 0.42), p(0.5, 0.64), p(0.72, 0.42)]);
            line(vec![
                p(0.16, 0.68),
                p(0.16, 0.86),
                p(0.84, 0.86),
                p(0.84, 0.68),
            ]);
        }
        Icon::Palette => {
            circle(p(0.5, 0.5), r.width() * 0.4);
            for (x, y) in [(0.36, 0.36), (0.58, 0.3), (0.68, 0.52), (0.48, 0.66)] {
                painter.circle_filled(p(x, y), r.width() * 0.06, color);
            }
        }
        Icon::Sparkle => {
            line(vec![
                p(0.5, 0.08),
                p(0.58, 0.42),
                p(0.92, 0.5),
                p(0.58, 0.58),
                p(0.5, 0.92),
                p(0.42, 0.58),
                p(0.08, 0.5),
                p(0.42, 0.42),
                p(0.5, 0.08),
            ]);
        }
    }
}
