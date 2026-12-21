//! Look and feel: a dark, stage-friendly theme with an amber accent.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(11, 13, 17);
pub const PANEL: Color32 = Color32::from_rgb(17, 20, 26);
pub const CARD: Color32 = Color32::from_rgb(24, 28, 36);
pub const CARD_HI: Color32 = Color32::from_rgb(33, 38, 49);
pub const BORDER: Color32 = Color32::from_rgb(42, 48, 60);
pub const TRACK: Color32 = Color32::from_rgb(9, 11, 14);
pub const TEXT: Color32 = Color32::from_rgb(231, 234, 240);
pub const DIM: Color32 = Color32::from_rgb(132, 141, 158);
pub const FAINT: Color32 = Color32::from_rgb(78, 86, 102);
pub const ACCENT: Color32 = Color32::from_rgb(255, 174, 38);
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(214, 104, 18);
pub const GREEN: Color32 = Color32::from_rgb(52, 211, 125);
pub const RED: Color32 = Color32::from_rgb(255, 89, 94);
pub const BLUE: Color32 = Color32::from_rgb(77, 163, 255);
pub const PURPLE: Color32 = Color32::from_rgb(170, 120, 255);

pub const RADIUS: u8 = 12;

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(22.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(11.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(10.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;

        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(RADIUS);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = TRACK;
        v.faint_bg_color = CARD;
        v.override_text_color = None;
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = ACCENT;
        v.error_fg_color = RED;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, ACCENT);

        let r = CornerRadius::same(8);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.weak_bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;

        w.inactive.bg_fill = CARD_HI;
        w.inactive.weak_bg_fill = CARD_HI;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;

        w.hovered.bg_fill = Color32::from_rgb(44, 51, 65);
        w.hovered.weak_bg_fill = Color32::from_rgb(44, 51, 65);
        w.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
        w.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 1.0;

        w.active.bg_fill = ACCENT_DEEP;
        w.active.weak_bg_fill = ACCENT_DEEP;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.active.corner_radius = r;

        w.open = w.hovered;
    });
}

/// Hue (0..1) to colour, for the hue meter.
pub fn hue_color(h: f32) -> Color32 {
    let c = egui::ecolor::Hsva::new(h.rem_euclid(1.0), 0.85, 1.0, 1.0);
    c.into()
}

/// Approximate Launchpad palette colours for swatches.
pub fn palette_color(idx: u8) -> Color32 {
    use crate::devices::palette::NAMED;
    let named = |n: &str| match n {
        "off" => Color32::from_rgb(30, 30, 30),
        "grey" => Color32::from_rgb(110, 110, 110),
        "white" | "cool_white" => Color32::from_rgb(240, 240, 240),
        "red" => Color32::from_rgb(255, 40, 40),
        "dim_red" => Color32::from_rgb(140, 20, 20),
        "orange" | "deep_orange" => Color32::from_rgb(255, 120, 20),
        "yellow" => Color32::from_rgb(255, 230, 40),
        "lime" => Color32::from_rgb(160, 255, 40),
        "green" => Color32::from_rgb(40, 230, 60),
        "dark_green" => Color32::from_rgb(20, 110, 30),
        "light_blue" => Color32::from_rgb(110, 200, 255),
        "blue" => Color32::from_rgb(40, 80, 255),
        "purple" => Color32::from_rgb(140, 60, 255),
        "pink" => Color32::from_rgb(255, 90, 200),
        "magenta" => Color32::from_rgb(255, 40, 220),
        "cyan" => Color32::from_rgb(40, 230, 255),
        "amber" => Color32::from_rgb(255, 170, 30),
        _ => FAINT,
    };
    NAMED
        .iter()
        .find(|(_, v)| *v == idx)
        .map(|(n, _)| named(n))
        .unwrap_or(FAINT)
}
