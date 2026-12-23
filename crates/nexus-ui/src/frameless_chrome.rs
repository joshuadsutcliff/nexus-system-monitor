//! Shared frameless window chrome for Windows and Linux.
//!
//! Both platforms run the main window with `.with_decorations(false)`, so the
//! app draws its own caption buttons and supplies border hit-testing for
//! interactive resize. macOS keeps native traffic lights over a transparent,
//! full-size-content titlebar and does not use this module.

use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use winit::window::ResizeDirection;

/// Which custom caption button to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptionKind {
    Minimize,
    Maximize { maximized: bool },
    Close,
}

/// Maps a pointer position near the viewport edge to a resize direction.
pub(crate) fn border_resize_direction(
    pos: Pos2,
    rect: Rect,
    border: f32,
) -> Option<ResizeDirection> {
    let left = pos.x - rect.left() <= border;
    let right = rect.right() - pos.x <= border;
    let top = pos.y - rect.top() <= border;
    let bottom = rect.bottom() - pos.y <= border;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}

/// Cursor icon that matches a resize direction.
pub(crate) fn resize_cursor(dir: ResizeDirection) -> egui::CursorIcon {
    match dir {
        ResizeDirection::West | ResizeDirection::East => egui::CursorIcon::ResizeHorizontal,
        ResizeDirection::North | ResizeDirection::South => egui::CursorIcon::ResizeVertical,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => egui::CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => egui::CursorIcon::ResizeNeSw,
    }
}

/// Draws one custom caption button and returns its click response.
pub(crate) fn draw_caption_button(
    ui: &mut egui::Ui,
    kind: CaptionKind,
    dark_mode: bool,
    icon_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(38.0, 28.0), egui::Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = match kind {
            CaptionKind::Close => {
                if pressed {
                    Color32::from_rgba_unmultiplied(196, 43, 43, 235)
                } else if hovered {
                    Color32::from_rgba_unmultiplied(220, 58, 58, 210)
                } else {
                    Color32::TRANSPARENT
                }
            }
            CaptionKind::Minimize | CaptionKind::Maximize { .. } => {
                if pressed {
                    if dark_mode {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 38)
                    } else {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 30)
                    }
                } else if hovered {
                    if dark_mode {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
                    } else {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 18)
                    }
                } else {
                    Color32::TRANSPARENT
                }
            }
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, CornerRadius::same(4), fill);
        }

        let icon_col = if matches!(kind, CaptionKind::Close) && (hovered || pressed) {
            Color32::WHITE
        } else if hovered || pressed {
            ui.visuals().strong_text_color()
        } else {
            icon_color
        };
        let stroke = Stroke::new(1.25, icon_col);
        let c = rect.center();
        match kind {
            CaptionKind::Minimize => {
                painter.line_segment(
                    [Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)],
                    stroke,
                );
            }
            CaptionKind::Maximize { maximized: false } => {
                let sq = Rect::from_center_size(c, Vec2::splat(9.0));
                painter.rect_stroke(sq, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
            }
            CaptionKind::Maximize { maximized: true } => {
                let front = Rect::from_min_size(Pos2::new(c.x - 4.5, c.y - 2.5), Vec2::splat(7.0));
                painter.rect_stroke(front, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
                let bx0 = front.left() + 2.0;
                let by0 = front.top() - 2.0;
                let bx1 = front.right() + 2.0;
                let by1 = front.bottom() - 2.0;
                painter.line_segment([Pos2::new(bx0, by0), Pos2::new(bx0, front.top())], stroke);
                painter.line_segment([Pos2::new(bx0, by0), Pos2::new(bx1, by0)], stroke);
                painter.line_segment([Pos2::new(bx1, by0), Pos2::new(bx1, by1)], stroke);
                painter.line_segment([Pos2::new(bx1, by1), Pos2::new(front.right(), by1)], stroke);
            }
            CaptionKind::Close => {
                painter.line_segment(
                    [
                        Pos2::new(c.x - 4.5, c.y - 4.5),
                        Pos2::new(c.x + 4.5, c.y + 4.5),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        Pos2::new(c.x + 4.5, c.y - 4.5),
                        Pos2::new(c.x - 4.5, c.y + 4.5),
                    ],
                    stroke,
                );
            }
        }
    }
    resp
}
