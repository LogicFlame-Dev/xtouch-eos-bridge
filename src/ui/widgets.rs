//! Custom-drawn widgets: cards, status pills, fader strips and parameter dials.

use std::time::Instant;

use egui::{
    epaint::{Mesh, PathShape, PathStroke},
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Response, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui,
};

use super::theme::*;
use crate::engine::FaderView;

/// A rounded card with an optional title row.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            if !title.is_empty() {
                ui.label(
                    RichText::new(title.to_uppercase())
                        .size(11.5)
                        .color(DIM)
                        .strong(),
                );
                ui.add_space(6.0);
            }
            add(ui)
        })
        .inner
}

/// Coloured dot + label, optionally pulsing.
pub fn pill(ui: &mut Ui, color: Color32, label: &str, detail: &str, pulse: bool) -> Response {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                let p = ui.painter();
                if pulse {
                    let t = ui.input(|i| i.time) as f32;
                    let k = (t * 2.2).sin() * 0.5 + 0.5;
                    p.circle_filled(
                        r.center(),
                        5.0 + 4.0 * k,
                        color.gamma_multiply(0.25 * (1.0 - k)),
                    );
                    ui.ctx().request_repaint();
                }
                p.circle_filled(r.center(), 4.5, color);
                ui.label(RichText::new(label).color(TEXT).strong());
                if !detail.is_empty() {
                    ui.label(RichText::new(detail).color(DIM).size(12.5));
                }
            });
        })
        .response
}

/// A pill whose text scrolls sideways when it's wider than `max_w`.
pub fn marquee_pill(ui: &mut Ui, color: Color32, text: &str, max_w: f32) -> Response {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, color);
                let font = egui::TextStyle::Body.resolve(ui.style());
                let galley = ui.painter().layout_no_wrap(text.to_string(), font, TEXT);
                let w = galley.size().x;
                let h = galley.size().y;
                let (rect, _) = ui.allocate_exact_size(vec2(w.min(max_w), h), Sense::hover());
                let p = ui.painter_at(rect);
                if w <= max_w {
                    p.galley(rect.min, galley, TEXT);
                } else {
                    // Scroll at 30 px/s, with a gap before the text comes round again.
                    let gap = 40.0;
                    let t = ui.input(|i| i.time) as f32;
                    let x = (t * 30.0) % (w + gap);
                    let first = rect.min - vec2(x, 0.0);
                    p.galley(first, galley.clone(), TEXT);
                    p.galley(first + vec2(w + gap, 0.0), galley, TEXT);
                    ui.ctx().request_repaint();
                }
            });
        })
        .response
}

/// Big primary button with a solid fill.
pub fn big_button(ui: &mut Ui, text: &str, fill: Color32) -> Response {
    let btn = egui::Button::new(
        RichText::new(text)
            .size(15.0)
            .strong()
            .color(Color32::BLACK),
    )
    .fill(fill)
    .corner_radius(CornerRadius::same(10))
    .min_size(vec2(130.0, 36.0));
    ui.add(btn)
}

/// Vertical gradient rectangle (bottom colour -> top colour).
fn gradient(rect: Rect, bottom: Color32, top: Color32) -> Shape {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_bottom(), bottom);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.left_top(), top);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    Shape::mesh(m)
}

fn recent(t: Option<Instant>, ms: u128) -> f32 {
    t.map(|t| {
        let e = t.elapsed().as_millis();
        if e >= ms {
            0.0
        } else {
            1.0 - e as f32 / ms as f32
        }
    })
    .unwrap_or(0.0)
}

/// One motorised-fader strip.
pub fn fader_strip(ui: &mut Ui, number: usize, f: &FaderView, label: &str) {
    let size = vec2(58.0, 292.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if !f.name.is_empty() {
        resp.on_hover_text(format!("Fader {number}: {}", f.name));
    }
    let p = ui.painter_at(rect.expand(6.0));
    let touched = recent(f.touched, 600);
    if touched > 0.0 || f.bumped {
        ui.ctx().request_repaint();
    }

    // Header: fader number and level
    p.text(
        pos2(rect.center().x, rect.top() + 9.0),
        Align2::CENTER_CENTER,
        format!("{number}"),
        FontId::proportional(15.0),
        TEXT,
    );
    // Scribble strip: what Eos has on the fader.
    let strip = Rect::from_min_size(pos2(rect.left() - 2.0, rect.top() + 20.0), vec2(62.0, 20.0));
    let named = !f.name.is_empty();
    p.rect(
        strip,
        CornerRadius::same(4),
        if named {
            Color32::from_rgb(16, 30, 48)
        } else {
            TRACK
        },
        Stroke::new(
            1.0,
            if named {
                BLUE.gamma_multiply(0.45)
            } else {
                BORDER
            },
        ),
        StrokeKind::Inside,
    );
    let col = if named {
        Color32::from_rgb(190, 222, 255)
    } else {
        FAINT
    };
    let text = if named { f.name.clone() } else { "-".into() };
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(11.0), col);
    let inner = strip.shrink2(vec2(4.0, 0.0));
    let (w, h) = (galley.size().x, galley.size().y);
    let y = strip.center().y - h / 2.0;
    if w <= inner.width() {
        p.galley(pos2(strip.center().x - w / 2.0, y), galley, col);
    } else {
        // Too long for the box: rest at the start, then scroll slowly round.
        let (speed, gap, pause) = (14.0, 24.0, 1.5);
        let travel = (w + gap) / speed;
        let t = (ui.input(|i| i.time) as f32 + number as f32 * 0.7) % (pause + travel);
        let x = (t - pause).max(0.0) * speed;
        let clip = ui.painter_at(inner);
        let first = pos2(inner.left() - x, y);
        clip.galley(first, galley.clone(), col);
        clip.galley(first + vec2(w + gap, 0.0), galley, col);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }

    let pct = format!("{:.0}", f.level * 100.0);
    let level_col = if f.bumped { ACCENT } else { DIM };
    p.text(
        pos2(rect.center().x, rect.top() + 52.0),
        Align2::CENTER_CENTER,
        pct,
        FontId::monospace(12.0),
        level_col,
    );

    // Track
    let track = Rect::from_min_max(
        pos2(rect.center().x - 9.0, rect.top() + 66.0),
        pos2(rect.center().x + 9.0, rect.bottom() - 30.0),
    );
    p.rect(
        track,
        CornerRadius::same(9),
        TRACK,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );

    // Scale ticks
    for i in 0..=10 {
        let y = egui::lerp(track.bottom()..=track.top(), i as f32 / 10.0);
        let w = if i % 5 == 0 { 7.0 } else { 4.0 };
        p.line_segment(
            [pos2(track.left() - 4.0 - w, y), pos2(track.left() - 4.0, y)],
            Stroke::new(1.0, FAINT),
        );
        p.line_segment(
            [
                pos2(track.right() + 4.0, y),
                pos2(track.right() + 4.0 + w, y),
            ],
            Stroke::new(1.0, FAINT),
        );
    }

    // Fill
    let level_y = egui::lerp(track.bottom()..=track.top(), f.level.clamp(0.0, 1.0));
    if f.level > 0.001 {
        let fill = Rect::from_min_max(
            pos2(track.left() + 3.0, level_y),
            pos2(track.right() - 3.0, track.bottom() - 3.0),
        );
        let (lo, hi) = if f.bumped {
            (ACCENT_DEEP, Color32::from_rgb(255, 236, 170))
        } else {
            (ACCENT_DEEP, ACCENT)
        };
        p.add(gradient(fill, lo.gamma_multiply(0.7), hi));
    }

    // Bump glow
    if f.bumped {
        let t = ui.input(|i| i.time) as f32;
        let k = (t * 8.0).sin() * 0.5 + 0.5;
        p.rect_stroke(
            track.expand(3.0 + 2.0 * k),
            CornerRadius::same(12),
            Stroke::new(2.0, ACCENT.gamma_multiply(0.4 + 0.4 * k)),
            StrokeKind::Outside,
        );
    }

    // Cap
    let cap = Rect::from_center_size(pos2(track.center().x, level_y), vec2(44.0, 18.0));
    let cap_fill =
        Color32::from_rgb(58, 64, 78).lerp_to_gamma(Color32::from_rgb(120, 128, 145), touched);
    p.rect(
        cap,
        CornerRadius::same(5),
        cap_fill,
        Stroke::new(1.0, Color32::from_rgb(150, 158, 175)),
        StrokeKind::Inside,
    );
    p.line_segment(
        [
            pos2(cap.left() + 6.0, cap.center().y),
            pos2(cap.right() - 6.0, cap.center().y),
        ],
        Stroke::new(2.0, Color32::WHITE),
    );

    // Footer
    let (tag, col) = if f.waiting_pickup {
        ("PICKUP", RED)
    } else if f.bumped {
        ("BUMP", ACCENT)
    } else {
        (label, DIM)
    };
    p.text(
        pos2(rect.center().x, rect.bottom() - 12.0),
        Align2::CENTER_CENTER,
        tag,
        FontId::proportional(11.0),
        col,
    );
}

/// Circular meter for a 0..1 parameter.
/// A parameter dial. `shown` is the value as Eos displays it (overrides the
/// percentage), `controls` names the encoders that turn it, one per line.
pub fn dial(
    ui: &mut Ui,
    name: &str,
    value: Option<f32>,
    shown: Option<&str>,
    controls: &[String],
    color: Color32,
    hue_ring: bool,
) {
    let extra = 14.0 * controls.len().max(2) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(104.0, 112.0 + extra), Sense::hover());
    let p = ui.painter_at(rect);
    let c = pos2(rect.center().x, rect.top() + 46.0);
    let r = 36.0;
    let start = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    let arc = |from: f32, to: f32| -> Vec<egui::Pos2> {
        let n = 48;
        (0..=n)
            .map(|i| {
                let a = start + sweep * (from + (to - from) * i as f32 / n as f32);
                c + vec2(a.cos(), a.sin()) * r
            })
            .collect()
    };
    p.add(PathShape::line(arc(0.0, 1.0), Stroke::new(7.0, TRACK)));
    if hue_ring {
        // Faint rainbow track so hue reads at a glance.
        let pts = arc(0.0, 1.0);
        for (i, w) in pts.windows(2).enumerate() {
            let h = i as f32 / (pts.len() - 1) as f32;
            p.line_segment(
                [w[0], w[1]],
                Stroke::new(3.0, hue_color(h).gamma_multiply(0.35)),
            );
        }
    }
    let text = match value {
        Some(v) => {
            let v = v.clamp(0.0, 1.0);
            let col = if hue_ring { hue_color(v) } else { color };
            if v > 0.002 {
                p.add(PathShape::line(arc(0.0, v), PathStroke::new(7.0, col)));
            }
            let a = start + sweep * v;
            p.circle_filled(c + vec2(a.cos(), a.sin()) * r, 6.0, Color32::WHITE);
            format!("{:.1}", v * 100.0)
        }
        None => "--".into(),
    };
    let text = shown
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(text);
    p.text(
        c,
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(14.0),
        TEXT,
    );
    p.text(
        pos2(rect.center().x, rect.top() + 100.0),
        Align2::CENTER_CENTER,
        name.to_uppercase(),
        FontId::proportional(11.5),
        DIM,
    );
    for (i, c) in controls.iter().enumerate() {
        let y = rect.top() + 118.0 + 14.0 * i as f32;
        p.text(
            pos2(rect.center().x, y),
            Align2::CENTER_CENTER,
            c,
            FontId::monospace(10.5),
            color.gamma_multiply(0.85),
        );
    }
}

/// Small chip that glows when a control was just used.
pub fn activity_chip(ui: &mut Ui, text: &str, at: Instant) {
    let k = recent(Some(at), 1500);
    if k > 0.0 {
        ui.ctx().request_repaint();
    }
    let fill = CARD_HI.lerp_to_gamma(ACCENT.gamma_multiply(0.55), k);
    // Allocated in one piece so a wrapping row moves it to the next line.
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), egui::FontId::monospace(12.0), TEXT);
    let size = galley.size() + vec2(16.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), fill);
    p.galley(rect.min + vec2(8.0, 3.0), galley, TEXT);
}

/// Heading used at the top of each screen.
pub fn screen_title(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(24.0).strong().color(TEXT));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).color(DIM));
    }
    ui.add_space(10.0);
}
