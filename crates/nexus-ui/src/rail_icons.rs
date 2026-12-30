//! Minimal vector icons for the collapsed sidebar rail, drawn with `egui::Painter` primitives.
//! Every icon uses a uniform 1.5 px stroke inside an 18 px box centered on the rail button.

use crate::views::{Destination, GuiView};
use egui::{Color32, Painter, Pos2, Rect, Stroke};

/// Icon box edge in points.
const BOX: f32 = 18.0;
/// Uniform stroke width in points.
const STROKE_W: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RailIcon {
    Dashboard,
    Performance,
    SystemInfo,
    Processes,
    InstalledApps,
    Services,
    Startup,
    Users,
    DiskSpace,
    Connections,
    Wireless,
    Chip,
    Power,
    Drivers,
    FlightRecorder,
    Benchmarks,
    Honesty,
    Settings,
    /// Generic page glyph for custom user pages.
    Page,
}

/// Maps a built-in [`GuiView`] exhaustively to its vector rail icon without relying on
/// localized or mutable English title strings. Custom user pages use [`RailIcon::Page`].
pub(crate) const fn rail_icon_for_view(view: GuiView) -> RailIcon {
    match view {
        GuiView::Dest(Destination::Summary) => RailIcon::Dashboard,
        GuiView::Dest(Destination::Performance) => RailIcon::Performance,
        GuiView::Dest(Destination::SystemInfo) => RailIcon::SystemInfo,
        GuiView::Dest(Destination::Processes) => RailIcon::Processes,
        GuiView::Dest(Destination::InstalledApps) => RailIcon::InstalledApps,
        GuiView::Dest(Destination::Services) => RailIcon::Services,
        GuiView::Dest(Destination::Startup) => RailIcon::Startup,
        GuiView::Dest(Destination::Users) => RailIcon::Users,
        GuiView::Dest(Destination::DiskSpace) => RailIcon::DiskSpace,
        GuiView::Dest(Destination::Connections) => RailIcon::Connections,
        GuiView::WirelessRadar => RailIcon::Wireless,
        GuiView::Dest(Destination::AppleSilicon) => RailIcon::Chip,
        GuiView::Dest(Destination::PowerAndFreq) => RailIcon::Power,
        GuiView::Dest(Destination::Drivers) => RailIcon::Drivers,
        GuiView::Dest(Destination::FlightRecorder) => RailIcon::FlightRecorder,
        GuiView::Dest(Destination::Benchmarks) => RailIcon::Benchmarks,
        GuiView::Honesty => RailIcon::Honesty,
        GuiView::Dest(Destination::Settings) => RailIcon::Settings,
    }
}

/// Paints `icon` centered at `center` in `color`.
pub(crate) fn paint_rail_icon(painter: &Painter, icon: RailIcon, center: Pos2, color: Color32) {
    let st = Stroke::new(STROKE_W, color);
    let h = BOX / 2.0 - STROKE_W / 2.0; // half extent of drawable area (8.25)
    let p = |x: f32, y: f32| Pos2::new(center.x + x, center.y + y);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], st);
    };
    let poly = |pts: &[(f32, f32)]| {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(egui::Shape::line(v, st));
    };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: u8| {
        painter.rect_stroke(
            Rect::from_min_max(p(x0, y0), p(x1, y1)),
            egui::CornerRadius::same(r),
            st,
            egui::StrokeKind::Middle,
        );
    };
    let circle = |x: f32, y: f32, r: f32| painter.circle_stroke(p(x, y), r, st);
    let dot = |x: f32, y: f32| painter.circle_filled(p(x, y), 1.1, color);
    match icon {
        RailIcon::Dashboard => {
            rect(-h, -h, -1.5, -1.5, 1);
            rect(1.5, -h, h, -1.5, 1);
            rect(-h, 1.5, -1.5, h, 1);
            rect(1.5, 1.5, h, h, 1);
        }
        RailIcon::Performance => {
            poly(&[
                (-h, 1.0),
                (-4.5, 1.0),
                (-2.0, -6.0),
                (1.5, 6.0),
                (4.0, -1.0),
                (h, -1.0),
            ]);
        }
        RailIcon::SystemInfo => {
            circle(0.0, 0.0, h);
            line((0.0, -0.5), (0.0, 4.0));
            dot(0.0, -3.8);
        }
        RailIcon::Processes => {
            line((-h, -5.5), (h, -5.5));
            line((-h, 0.0), (h, 0.0));
            line((-h, 5.5), (h, 5.5));
            dot(-3.0, -5.5);
            dot(3.0, 0.0);
            dot(-1.0, 5.5);
        }
        RailIcon::InstalledApps => {
            rect(-h, -h, -1.0, -1.0, 1);
            rect(1.0, -h, h, -1.0, 1);
            rect(-h, 1.0, -1.0, h, 1);
            line((5.0, 1.0), (5.0, h));
            line((1.0, 5.0), (h, 5.0));
        }
        RailIcon::Services => {
            circle(0.0, 0.0, 2.5);
            for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                line((dx * 4.5, dy * 4.5), (dx * h, dy * h));
            }
        }
        RailIcon::Startup => {
            line((0.0, -h), (0.0, -1.0));
            poly(&[
                (-4.0, -6.5),
                (-h + 0.5, 0.0),
                (-4.5, 6.5),
                (4.5, 6.5),
                (h - 0.5, 0.0),
                (4.0, -6.5),
            ]);
        }
        RailIcon::Users => {
            circle(0.0, -3.5, 3.0);
            poly(&[
                (-h, h),
                (-h, 3.5),
                (-5.0, 1.0),
                (5.0, 1.0),
                (h, 3.5),
                (h, h),
            ]);
        }
        RailIcon::DiskSpace => {
            rect(-h, -h + 2.0, h, h - 2.0, 2);
            line((-h, 2.0), (h, 2.0));
            dot(4.5, 5.0);
        }
        RailIcon::Connections => {
            circle(-5.0, -4.5, 2.0);
            circle(5.0, -4.5, 2.0);
            circle(0.0, 5.0, 2.0);
            line((-3.0, -4.5), (3.0, -4.5));
            line((-4.0, -2.8), (-1.0, 3.2));
            line((4.0, -2.8), (1.0, 3.2));
        }
        RailIcon::Wireless => {
            dot(0.0, 6.0);
            for (r, a) in [(4.5_f32, 0.9_f32), (8.0, 0.8)] {
                let pts: Vec<(f32, f32)> = (0..=8)
                    .map(|i| {
                        let t = -a + 2.0 * a * i as f32 / 8.0;
                        (r * t.sin(), 6.0 - r * t.cos())
                    })
                    .collect();
                poly(&pts);
            }
        }
        RailIcon::Chip => {
            rect(-5.0, -5.0, 5.0, 5.0, 1);
            for k in [-2.5_f32, 2.5] {
                line((k, -5.0), (k, -h));
                line((k, 5.0), (k, h));
                line((-5.0, k), (-h, k));
                line((5.0, k), (h, k));
            }
        }
        RailIcon::Power => {
            poly(&[
                (1.5, -h),
                (-4.5, 1.0),
                (0.0, 1.0),
                (-1.5, h),
                (4.5, -1.5),
                (0.0, -1.5),
                (1.5, -h),
            ]);
        }
        RailIcon::Drivers => {
            rect(-h, -4.0, h, 4.0, 1);
            line((-4.0, -4.0), (-4.0, -h));
            line((0.0, -4.0), (0.0, -h));
            line((4.0, -4.0), (4.0, -h));
            line((-4.0, 4.0), (-4.0, h));
        }
        RailIcon::FlightRecorder => {
            circle(0.0, 0.0, h);
            painter.circle_filled(p(0.0, 0.0), 3.0, color);
        }
        RailIcon::Benchmarks => {
            line((-h, h), (h, h));
            rect(-h + 1.0, 1.0, -3.5, h, 0);
            rect(-2.0, -3.0, 2.0, h, 0);
            rect(3.5, -h, h - 1.0, h, 0);
        }
        RailIcon::Honesty => {
            poly(&[
                (0.0, -h),
                (h - 1.0, -4.5),
                (h - 1.0, 1.0),
                (0.0, h),
                (-h + 1.0, 1.0),
                (-h + 1.0, -4.5),
                (0.0, -h),
            ]);
            poly(&[(-3.5, 0.0), (-1.0, 3.0), (4.0, -3.0)]);
        }
        RailIcon::Settings => {
            line((-h, -5.0), (h, -5.0));
            line((-h, 5.0), (h, 5.0));
            painter.circle_filled(p(-3.0, -5.0), 2.2, color);
            painter.circle_filled(p(3.5, 5.0), 2.2, color);
        }
        RailIcon::Page => {
            poly(&[
                (-5.5, -h),
                (2.5, -h),
                (6.0, -4.5),
                (6.0, h),
                (-5.5, h),
                (-5.5, -h),
            ]);
            line((-2.0, 1.0), (2.5, 1.0));
            line((-2.0, 4.5), (2.5, 4.5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::Destination;

    #[test]
    fn every_sidebar_view_and_settings_has_distinct_non_page_icon() {
        let mut seen = Vec::new();
        let mut views: Vec<GuiView> = GuiView::ALL_SIDEBAR.to_vec();
        views.push(GuiView::Dest(Destination::Settings));
        for view in views {
            let icon = rail_icon_for_view(view);
            assert_ne!(icon, RailIcon::Page, "{view:?} fell back to Page");
            assert!(!seen.contains(&icon), "{view:?} reuses icon {icon:?}");
            seen.push(icon);
        }
        assert_eq!(seen.len(), GuiView::ALL_SIDEBAR.len() + 1);
        for (_, section_views) in GuiView::SIDEBAR_SECTIONS {
            for &view in section_views {
                assert_ne!(rail_icon_for_view(view), RailIcon::Page);
            }
        }
    }

    #[test]
    fn every_icon_paints_without_panic() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let painter = ui.painter().clone();
                for icon in [
                    RailIcon::Dashboard,
                    RailIcon::Performance,
                    RailIcon::SystemInfo,
                    RailIcon::Processes,
                    RailIcon::InstalledApps,
                    RailIcon::Services,
                    RailIcon::Startup,
                    RailIcon::Users,
                    RailIcon::DiskSpace,
                    RailIcon::Connections,
                    RailIcon::Wireless,
                    RailIcon::Chip,
                    RailIcon::Power,
                    RailIcon::Drivers,
                    RailIcon::FlightRecorder,
                    RailIcon::Benchmarks,
                    RailIcon::Honesty,
                    RailIcon::Settings,
                    RailIcon::Page,
                ] {
                    paint_rail_icon(&painter, icon, Pos2::new(40.0, 40.0), Color32::WHITE);
                }
            });
        });
        out.textures_delta.clear();
    }
}
