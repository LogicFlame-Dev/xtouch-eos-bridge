//! Our own title bar: the OS one is hidden so the app's top bar fills the top
//! of the window. macOS keeps its traffic-light buttons over our bar; Windows
//! and Linux get our own minimise / maximise / close buttons and resize edges.

use egui::{CursorIcon, Pos2, Rect, ResizeDirection, Sense, Ui, ViewportCommand};

use super::theme::*;

/// macOS keeps the native frame (title bar made transparent, traffic lights shown).
pub const NATIVE_FRAME: bool = cfg!(target_os = "macos");

/// Room for the macOS traffic lights at the left of the top bar.
pub const LEFT_INSET: f32 = if NATIVE_FRAME { 72.0 } else { 4.0 };

/// Width of the grab zone along the window edges.
const EDGE: f32 = 6.0;

/// Make the empty parts of `ui` drag the window. Call before adding widgets,
/// so they stay clickable on top of it.
pub fn drag_area(ui: &mut Ui) {
    let rect = ui.max_rect().expand2(egui::vec2(14.0, 12.0));
    let resp = ui.interact(
        rect,
        ui.scope_id().with("title_drag"),
        Sense::click_and_drag(),
    );
    if resp.double_clicked() {
        let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!max));
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Minimise, maximise and close, drawn right to left. Nothing on macOS.
pub fn buttons(ui: &mut Ui, close_tip: &str) {
    if NATIVE_FRAME {
        return;
    }
    let ctx = ui.ctx().clone();
    let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    if button(ui, "✕", RED, close_tip) {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    let (icon, tip) = if max {
        ("❐", "Restore")
    } else {
        ("☐", "Maximise")
    };
    if button(ui, icon, CARD_HI, tip) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
    }
    if button(ui, "—", CARD_HI, "Minimise") {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    ui.add_space(10.0);
}

fn button(ui: &mut Ui, icon: &str, hover: egui::Color32, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(34.0, 28.0), Sense::click());
    let resp = resp.on_hover_text(tip);
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), hover);
    }
    let colour = if resp.hovered() { TEXT } else { DIM };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(14.0),
        colour,
    );
    resp.clicked()
}

/// Which edge or corner a point is on, if any.
fn edge_at(rect: Rect, p: Pos2) -> Option<ResizeDirection> {
    let (l, r) = (p.x - rect.left() < EDGE, rect.right() - p.x < EDGE);
    let (t, b) = (p.y - rect.top() < EDGE, rect.bottom() - p.y < EDGE);
    Some(match (l, r, t, b) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}

/// Resize from the window edges (the OS frame that normally does it is gone).
/// Call last in the frame so the cursor set here wins. Also draws a thin border.
pub fn resize_edges(ctx: &egui::Context) {
    if NATIVE_FRAME {
        return;
    }
    let rect = ctx.content_rect();
    let max = ctx.input(|i| {
        i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)
    });
    if !max {
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("frame"),
        ))
        .rect_stroke(
            rect,
            egui::CornerRadius::ZERO,
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
    }
    if max {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let Some(dir) = edge_at(rect, pos) else {
        return;
    };
    ctx.set_cursor_icon(match dir {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_corners() {
        let r = Rect::from_min_size(Pos2::ZERO, egui::vec2(100.0, 100.0));
        assert_eq!(edge_at(r, Pos2::new(50.0, 50.0)), None);
        assert_eq!(
            edge_at(r, Pos2::new(2.0, 50.0)),
            Some(ResizeDirection::West)
        );
        assert_eq!(
            edge_at(r, Pos2::new(98.0, 98.0)),
            Some(ResizeDirection::SouthEast)
        );
        assert_eq!(
            edge_at(r, Pos2::new(50.0, 1.0)),
            Some(ResizeDirection::North)
        );
    }
}
