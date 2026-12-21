//! Live screen: faders, selection parameters and surface activity.

use egui::{RichText, Ui};

use super::theme::*;
use super::{widgets, App, Tab};
use crate::engine::Status;
use crate::mapping::Action;

pub fn show(app: &mut App, ui: &mut Ui, st: &Status) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if !app.is_running() {
            stopped(app, ui, st);
            return;
        }
        widgets::screen_title(ui, "Live", "What the surface and Eos are doing right now.");

        if !st.eos_online() {
            banner(
                ui,
                RED,
                &format!("Waiting for Eos at {}", st.eos_target),
                &format!(
                    "In Eos: Setup > System > Show Control > OSC. Turn on OSC RX and TX, set RX port {} and TX port {}, and set the TX IP address to this computer.",
                    app.settings.eos.send_port, app.settings.eos.listen_port
                ),
            );
            ui.add_space(12.0);
        }

        // ---- Faders --------------------------------------------------------
        let mapping = app.mapping.clone();
        widgets::card(ui, &format!("Faders · page {}", st.page), |ui| {
            egui::ScrollArea::horizontal().id_salt("faders").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    for (i, f) in st.faders.iter().enumerate() {
                        let n = i as u32 + 1;
                        let bound = mapping.as_ref().and_then(|m| {
                            m.bindings
                                .iter()
                                .find(|b| b.action == Action::Fader(n))
                                .map(|b| b.control.clone())
                                .or_else(|| {
                                    m.bindings
                                        .iter()
                                        .any(|b| matches!(b.action, Action::FaderStep { fader, .. } if fader == n))
                                        .then(|| "pads".to_string())
                                })
                        });
                        let label = bound.as_deref().map(short_control).unwrap_or_else(|| "unmapped".into());
                        widgets::fader_strip(ui, i + 1, f, &label);
                    }
                });
            });
        });
        ui.add_space(14.0);

        let has_pads = mapping.as_ref().is_some_and(|m| m.bindings.iter().any(|b| b.control.starts_with("pad.")));
        let mut clicked: Option<String> = None;
        ui.columns(2, |cols| {
            // ---- Pads (Launchpad) -------------------------------------------
            if has_pads {
                let title = if st.pad_mode.is_empty() {
                    "Pads".to_string()
                } else {
                    format!("Pads · {}", crate::mapping::mode_name(&st.pad_mode))
                };
                widgets::card(&mut cols[0], &title, |ui| {
                    clicked = pad_grid(ui, st, mapping.as_ref());
                });
                cols[0].add_space(14.0);
            }
            // ---- Selection -------------------------------------------------
            let has_params = mapping.as_ref().is_some_and(|m| m.bindings.iter().any(|b| matches!(b.action, Action::Param { .. })));
            // A pad surface with no fixture controls has nothing to show here.
            if !has_pads || has_params {
                widgets::card(&mut cols[0], "Selection", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(st.selected.to_string()).size(40.0).strong().color(if st.selected > 0 { BLUE } else { FAINT }));
                        ui.vertical(|ui| {
                            ui.add_space(8.0);
                            ui.label(RichText::new("channels selected").color(DIM));
                            let hint = if st.selected > 0 || !st.param_text.is_empty() { "Fixture encoders are live" } else { "Fixture-only encoders are idle" };
                            ui.label(RichText::new(hint).size(12.0).color(FAINT));
                        });
                    });
                    ui.add_space(8.0);
                    let mut paths: Vec<String> = mapping
                        .as_ref()
                        .map(|m| {
                            let mut v: Vec<String> = m
                                .bindings
                                .iter()
                                .filter(|b| b.control.contains("encoder"))
                                .filter_map(|b| match &b.action {
                                    Action::Param { path, .. } => Some(path.clone()),
                                    _ => None,
                                })
                                .collect();
                            v.dedup();
                            v
                        })
                        .unwrap_or_default();
                    paths.sort_by_key(|p| param_order(p));
                    paths.dedup();
                    if paths.is_empty() {
                        ui.label(RichText::new("No parameter encoders in this mapping.").color(FAINT));
                    }
                    ui.horizontal_wrapped(|ui| {
                        for p in &paths {
                            let (name, col, hue) = param_style(p);
                            let controls = mapping.as_ref().map(|m| encoders_for(m, p)).unwrap_or_default();
                            widgets::dial(ui, &name, st.params.get(p).copied(), st.param_text.get(p).map(String::as_str), &controls, col, hue);
                        }
                    });
                });
            }

            // ---- Playback --------------------------------------------------
            widgets::card(&mut cols[1], "Playback", |ui| playback(ui, st));
            cols[1].add_space(14.0);

            // ---- Activity --------------------------------------------------
            widgets::card(&mut cols[1], "Surface activity", |ui| {
                match &st.last_control {
                    Some((ev, _)) => {
                        let action = mapping
                            .as_ref()
                            .and_then(|m| m.bindings.iter().find(|b| b.control == ev.control))
                            .map(|b| b.label.clone().unwrap_or_else(|| b.action.describe()))
                            .unwrap_or_else(|| "not mapped".into());
                        ui.label(RichText::new(&ev.control).size(22.0).monospace().color(ACCENT));
                        ui.label(RichText::new(format!("{:?}  ->  {action}", ev.kind)).color(DIM));
                    }
                    None => {
                        ui.label(RichText::new("Touch something on the surface").color(FAINT));
                    }
                }
                ui.add_space(10.0);
                let mut recent: Vec<_> = st.activity.iter().collect();
                recent.sort_by(|a, b| b.1.cmp(a.1));
                ui.horizontal_wrapped(|ui| {
                    for (c, at) in recent.into_iter().take(18) {
                        widgets::activity_chip(ui, c, *at);
                    }
                });
            });
        });
        if let Some(control) = clicked {
            app.press_control(&control);
        }
    });
}

/// The Launchpad as it looks right now: top buttons, the 8x8 grid and the
/// side column, lit with the colours sent to the device. Click to press.
fn pad_grid(ui: &mut Ui, st: &Status, mapping: Option<&crate::mapping::Mapping>) -> Option<String> {
    let cell = 40.0;
    let gap = 6.0;
    let size = egui::vec2(9.0 * cell + 8.0 * gap, 9.0 * cell + 8.0 * gap);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut clicked = None;
    let label_of = |c: &str| {
        mapping
            .and_then(|m| m.bindings.iter().find(|b| b.control == c))
            .map(|b| b.label.clone().unwrap_or_else(|| b.action.describe()))
    };
    for row in 0..9 {
        for col in 0..9 {
            let control = match (row, col) {
                (0, 8) => continue, // the logo corner
                (0, c) => format!("button.top.{}", c + 1),
                (r, 8) => format!("button.side.{r}"),
                (r, c) => format!("pad.{}.{}", 9 - r, c + 1),
            };
            let round = row == 0 || col == 8;
            let min = rect.min + egui::vec2(col as f32 * (cell + gap), row as f32 * (cell + gap));
            let r = egui::Rect::from_min_size(min, egui::vec2(cell, cell));
            let id = ui.scope_id().with(("pad", row, col));
            let resp = ui.interact(r, id, egui::Sense::click());
            let value = st.surface.get(&control).copied().unwrap_or(0);
            let rgb = st
                .locked
                .then(|| st.surface_rgb.get(&control))
                .flatten()
                .filter(|c| **c != [0, 0, 0]);
            let lit = value > 0 || rgb.is_some();
            let mut fill = match rgb {
                Some(c) => egui::Color32::from_rgb(c[0], c[1], c[2]),
                None if lit => palette_color(value),
                None => CARD_HI,
            };
            let lit = if st.locked { rgb.is_some() } else { lit };
            if st.locked && rgb.is_none() {
                fill = CARD_HI;
            }
            if resp.hovered() {
                fill = fill.gamma_multiply(1.15);
            }
            let p = ui.painter();
            if round {
                p.circle_filled(r.center(), cell * 0.36, fill);
            } else {
                p.rect_filled(r, egui::CornerRadius::same(6), fill);
                if lit {
                    p.rect_stroke(
                        r.shrink(1.0),
                        egui::CornerRadius::same(6),
                        egui::Stroke::new(1.0, egui::Color32::WHITE.gamma_multiply(0.25)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            let mapped = label_of(&control);
            if mapped.is_none() {
                p.circle_filled(r.center(), 2.0, FAINT);
            }
            let resp = match mapped {
                Some(text) => resp.on_hover_text(format!("{control}\n{text}")),
                None => resp.on_hover_text(format!("{control}\nnot mapped")),
            };
            if resp.clicked() {
                clicked = Some(control);
            }
        }
    }
    clicked
}

/// Active and pending cue of the cue list Eos has selected for this user.
fn playback(ui: &mut Ui, st: &Status) {
    let Some(active) = &st.cue_active else {
        ui.label(RichText::new("No cue running").color(DIM));
        ui.label(
            RichText::new("Eos shows the selected cue list here once a cue has run.")
                .size(12.0)
                .color(FAINT),
        );
        if let Some(p) = &st.cue_pending {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "Next: cue {}{}",
                    p.cue,
                    if p.label.is_empty() {
                        String::new()
                    } else {
                        format!("  {}", p.label)
                    }
                ))
                .color(TEXT),
            );
        }
        return;
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Cue {}", active.cue))
                .size(30.0)
                .strong()
                .color(ACCENT),
        );
        ui.vertical(|ui| {
            ui.add_space(4.0);
            if !active.list.is_empty() {
                ui.label(
                    RichText::new(format!("List {}", active.list))
                        .size(12.0)
                        .color(DIM),
                );
            }
            let label = if active.label.is_empty() {
                "No label"
            } else {
                active.label.as_str()
            };
            ui.label(RichText::new(label).color(if active.label.is_empty() {
                FAINT
            } else {
                TEXT
            }));
        });
    });
    if let Some(p) = st.cue_progress {
        ui.add_space(6.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, TRACK);
        let mut done = rect;
        done.set_width(rect.width() * p.clamp(0.0, 1.0));
        painter.rect_filled(done, 3.0, if p >= 0.999 { GREEN } else { ACCENT });
    }
    ui.add_space(8.0);
    match &st.cue_pending {
        Some(p) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new("NEXT").size(11.0).color(FAINT));
                let list = if !p.list.is_empty() && p.list != active.list {
                    format!("{}/", p.list)
                } else {
                    String::new()
                };
                ui.label(
                    RichText::new(format!("Cue {list}{}", p.cue))
                        .strong()
                        .color(TEXT),
                );
                if !p.label.is_empty() {
                    ui.label(RichText::new(&p.label).color(DIM));
                }
            });
        }
        None => {
            ui.label(RichText::new("End of list").size(12.0).color(FAINT));
        }
    }
}

fn stopped(app: &mut App, ui: &mut Ui, st: &Status) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("Ready when you are")
                .size(30.0)
                .strong()
                .color(TEXT),
        );
        ui.add_space(4.0);
        ui.label(RichText::new("Connect your surface to Eos with one click.").color(DIM));
        ui.add_space(24.0);

        let ready = app.ready();
        let device = app.device().map(|d| d.name.to_string());
        let rows = [
            (
                device.is_some(),
                format!("Surface: {}", device.unwrap_or_else(|| "not chosen".into())),
            ),
            (
                app.settings
                    .midi_in
                    .as_ref()
                    .is_some_and(|p| app.ports_in.contains(p)),
                format!(
                    "MIDI: {}",
                    app.settings
                        .midi_in
                        .clone()
                        .unwrap_or_else(|| "not found".into())
                ),
            ),
            (
                true,
                format!(
                    "Eos: {}:{}",
                    app.settings.eos.host, app.settings.eos.send_port
                ),
            ),
            (
                app.mapping.is_some(),
                format!("Mapping: {}", app.mapping_src.label()),
            ),
        ];
        egui::Frame::new()
            .fill(CARD)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(egui::CornerRadius::same(RADIUS))
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_width(420.0);
                for (ok, text) in rows {
                    ui.horizontal(|ui| {
                        let (icon, col) = if ok { ("✔", GREEN) } else { ("✖", RED) };
                        ui.label(RichText::new(icon).color(col).strong());
                        ui.label(RichText::new(text).color(TEXT));
                    });
                }
            });
        ui.add_space(20.0);
        match ready {
            Ok(()) => {
                if widgets::big_button(ui, "▶  START BRIDGE", GREEN).clicked() {
                    app.start();
                }
            }
            Err(why) => {
                ui.label(RichText::new(why).color(ACCENT));
                ui.add_space(8.0);
                if widgets::big_button(ui, "Open Setup", ACCENT).clicked() {
                    app.tab = Tab::Setup;
                }
            }
        }
        if let Some(e) = &st.error {
            ui.add_space(16.0);
            ui.label(RichText::new(format!("Last error: {e}")).color(RED));
        }
    });
}

pub fn banner(ui: &mut Ui, color: egui::Color32, title: &str, body: &str) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.6)))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().color(color));
            if !body.is_empty() {
                ui.label(RichText::new(body).color(DIM));
            }
        });
}

/// Controls bound to a parameter, one line per layer, e.g.
/// ["T3 · T4 fine", "B: F1 · T8"].
fn encoders_for(m: &crate::mapping::Mapping, path: &str) -> Vec<String> {
    let (mut a, mut b): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for bind in &m.bindings {
        let Action::Param { path: p, step } = &bind.action else {
            continue;
        };
        if p != path {
            continue;
        }
        let c = bind.control.as_str();
        let (layer_b, rest) = match c.replace(".b.", ".").as_str() {
            r if c.contains(".b.") => (true, r.to_string()),
            r => (false, r.to_string()),
        };
        let short = rest
            .replace("encoder.top.", "T")
            .replace("encoder.right.", "R")
            .replace("encoder.", "")
            .replace("fader.", "F");
        let fine = c.contains("encoder") && *step < 0.01;
        let n = if fine { format!("{short} fine") } else { short };
        let list = if layer_b { &mut b } else { &mut a };
        if !list.contains(&n) {
            list.push(n);
        }
    }
    let mut out = vec![];
    if !a.is_empty() {
        out.push(a.join(" · "));
    }
    if !b.is_empty() {
        out.push(format!("B: {}", b.join(" · ")));
    }
    out
}

fn short_control(c: &str) -> String {
    c.replace("fader.", "F")
        .replace("button.", "")
        .replace("encoder.", "")
}

fn param_order(p: &str) -> usize {
    [
        "pan",
        "tilt",
        "zoom",
        "color/hue",
        "color/sat",
        "ctc",
        "color_wheel",
        "gobo",
        "gobo_rotate",
        "iris",
        "edge",
        "frost",
        "intens",
    ]
    .iter()
    .position(|x| *x == p)
    .unwrap_or(99)
}

fn param_style(p: &str) -> (String, egui::Color32, bool) {
    match p {
        "pan" => ("Pan".into(), BLUE, false),
        "tilt" => ("Tilt".into(), PURPLE, false),
        "zoom" => ("Zoom".into(), GREEN, false),
        "color/hue" => ("Hue".into(), ACCENT, true),
        "color/sat" => (
            "Saturation".into(),
            egui::Color32::from_rgb(255, 120, 180),
            false,
        ),
        "ctc" => ("CCT".into(), egui::Color32::from_rgb(255, 205, 140), false),
        "color_wheel" => (
            "Colour wheel".into(),
            egui::Color32::from_rgb(255, 150, 90),
            false,
        ),
        "gobo" => ("Gobo".into(), egui::Color32::from_rgb(150, 200, 255), false),
        "gobo_rotate" => (
            "Gobo spin".into(),
            egui::Color32::from_rgb(120, 170, 240),
            false,
        ),
        "iris" => ("Iris".into(), egui::Color32::from_rgb(200, 200, 210), false),
        "edge" => ("Edge".into(), egui::Color32::from_rgb(180, 220, 200), false),
        "frost" => (
            "Frost".into(),
            egui::Color32::from_rgb(210, 230, 255),
            false,
        ),
        "intens" => ("Intensity".into(), ACCENT, false),
        other => (other.to_string(), ACCENT, false),
    }
}
