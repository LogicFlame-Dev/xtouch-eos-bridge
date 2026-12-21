//! Live screen: faders, selection parameters and surface activity.

use egui::{RichText, Ui};

use super::theme::*;
use super::{widgets, App, Tab};
use crate::engine::Status;
use crate::mapping::Action;

/// How long the Select dial flashes after it's pushed.
const PUSH_FLASH: std::time::Duration = std::time::Duration::from_millis(300);
/// Launchpad pads card beside a Fire: its 9 x 9 grid at full size plus margins.
const PADS_CARD_W: f32 = 436.0;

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
        // The programming surface beside the main one, if it's running.
        let prog_st = app
            .prog_running()
            .then(|| crate::engine::lock(&app.prog_status).clone());
        let prog_name = app
            .settings
            .prog
            .as_ref()
            .and_then(|p| p.device())
            .map(|d| d.name);
        let faders_title = match (&prog_st, app.device()) {
            (Some(_), Some(d)) => format!("Faders · page {} · {}", st.page, d.name),
            _ => format!("Faders · page {}", st.page),
        };
        // Surface activity, beside the faders.
        let activity = |ui: &mut Ui| {
                // With two surfaces, whichever was touched last.
                let prog_last = prog_st.as_ref().and_then(|p| p.last_control.clone());
                let (last, last_map, from) = match (&st.last_control, prog_last) {
                    (Some(a), Some(b)) if b.1 > a.1 => (Some(b), app.prog_mapping.clone(), prog_name),
                    (None, Some(b)) => (Some(b), app.prog_mapping.clone(), prog_name),
                    (a, _) => (a.clone(), mapping.clone(), prog_name.and(app.device().map(|d| d.name))),
                };
                match &last {
                    Some((ev, _)) => {
                        let action = last_map
                            .as_ref()
                            .and_then(|m| m.bindings.iter().find(|b| b.control == ev.control))
                            .map(|b| b.label.clone().unwrap_or_else(|| b.action.describe()))
                            .unwrap_or_else(|| "not mapped".into());
                        if let Some(name) = from {
                            ui.label(RichText::new(name).size(11.0).color(FAINT));
                        }
                        ui.label(RichText::new(&ev.control).size(22.0).monospace().color(ACCENT));
                        ui.label(RichText::new(format!("{:?}  ->  {action}", ev.kind)).color(DIM));
                    }
                    None => {
                        ui.label(RichText::new("Touch something on the surface").color(FAINT));
                    }
                }
                ui.add_space(10.0);
                let mut recent: Vec<(String, &std::time::Instant)> =
                    st.activity.iter().map(|(c, t)| (c.clone(), t)).collect();
                if let (Some(p), Some(name)) = (&prog_st, prog_name) {
                    let short = name.rsplit(' ').next().unwrap_or(name);
                    recent.extend(p.activity.iter().map(|(c, t)| (format!("{short} {c}"), t)));
                }
                recent.sort_by(|a, b| b.1.cmp(a.1));
                ui.horizontal_wrapped(|ui| {
                    for (c, at) in recent.into_iter().take(8) {
                        widgets::activity_chip(ui, &c, *at);
                    }
                });
        };
        // Faders on the left; playback and surface activity beside them.
        let gap = 14.0;
        let n = st.faders.len().max(1) as f32;
        // Room for every fader if it fits, leaving at least 300 px beside it.
        let needed = n * 58.0 + (n - 1.0) * 10.0 + 34.0;
        let avail = ui.available_width();
        let left_w = needed.min(avail - gap - 280.0).max(320.0);
        let right_w = (avail - left_w - gap).max(200.0);
        ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(left_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(left_w);
        widgets::card(ui, &faders_title, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::horizontal().id_salt("faders").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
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
        });
        ui.add_space(gap);
        ui.allocate_ui_with_layout(egui::vec2(right_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(right_w);
            widgets::card(ui, "Playback", |ui| {
                ui.set_width(ui.available_width());
                playback(ui, st)
            });
            ui.add_space(gap);
            widgets::card(ui, "Surface activity", |ui| {
                ui.set_width(ui.available_width());
                activity(ui)
            });
        });
        });
        ui.add_space(14.0);

        let fire = app.device().is_some_and(|d| d.id == "akai-fire");
        let has_pads = mapping.as_ref().is_some_and(|m| m.bindings.iter().any(|b| b.control.starts_with("pad.")));
        let grid = app.device().and_then(|d| d.grid).unwrap_or((8, 8));
        let mut clicked: Option<String> = None;
        // ---- The Akai Fire, laid out like the real thing ---------------------
        if fire {
            let main = if prog_st.is_some() { " · main surface" } else { "" };
            let title = if st.pad_mode.is_empty() {
                format!("Akai Fire{main}")
            } else {
                format!("Akai Fire{main} · {}", crate::mapping::mode_name(&st.pad_mode))
            };
            widgets::card(ui, &title, |ui| {
                clicked = fire_surface(ui, st, mapping.as_ref(), 1.0);
            });
            ui.add_space(14.0);
        }
        // ---- The programming surface beside the main one ---------------------
        let mut prog_clicked: Option<String> = None;
        let launchpad = has_pads && !fire;
        let prog_info = app.settings.prog.as_ref().and_then(|p| p.device());
        let prog_fire = prog_info.as_ref().is_some_and(|d| d.id == "akai-fire");
        // A Launchpad main with a Fire keypad: put the two side by side, the
        // Fire drawn compact so both fit.
        let side_by_side = launchpad && prog_fire && prog_st.is_some();
        if !side_by_side {
            if let Some(pst) = &prog_st {
                prog_clicked = prog_card(ui, app, pst, 1.0);
                ui.add_space(14.0);
            }
        }
        // ---- Pads (Launchpad) -----------------------------------------------
        let pads_card = |ui: &mut Ui, clicked: &mut Option<String>| {
                let main = if prog_st.is_some() { " · main surface" } else { "" };
                let title = if st.pad_mode.is_empty() {
                    format!("Pads{main}")
                } else {
                    format!("Pads{main} · {}", crate::mapping::mode_name(&st.pad_mode))
                };
                widgets::card(ui, &title, |ui| {
                    *clicked = pad_grid(ui, st, mapping.as_ref(), grid);
                    if st.pad_mode == "keypad" {
                        ui.add_space(10.0);
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(6, 8, 12))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let text = if st.cmd_line.is_empty() { "Command line" } else { st.cmd_line.as_str() };
                                ui.label(RichText::new(text).monospace().size(13.0).color(if st.cmd_line.is_empty() { FAINT } else { TEXT }));
                            });
                    }
                    // Only surfaces with a screen (the Fire draws its own card).
                    if !st.screen.is_empty() && app.device().is_some_and(|d| (d.build)().has_screen()) {
                        ui.add_space(10.0);
                        screen_preview(ui, &st.screen);
                    }
                });
        };
        if side_by_side {
            // The pads card just fits its grid; the Fire gets the rest.
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(PADS_CARD_W);
                    pads_card(ui, &mut clicked);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    if let Some(pst) = &prog_st {
                        let k = ((ui.available_width() - 32.0) / 900.0).clamp(0.62, 1.0);
                        prog_clicked = prog_card(ui, app, pst, k.min(0.8));
                    }
                });
            });
            ui.add_space(14.0);
        }
        let launchpad = launchpad && !side_by_side;
        ui.columns(if launchpad { 2 } else { 1 }, |cols| {
            // ---- Pads (Launchpad) -------------------------------------------
            if launchpad {
                pads_card(&mut cols[0], &mut clicked);
            }
            // ---- Selection -------------------------------------------------
            let has_params = mapping.as_ref().is_some_and(|m| m.bindings.iter().any(|b| matches!(b.action, Action::Param { .. })));
            // A pad surface with no fixture controls has nothing to show here.
            if !has_pads || has_params {
                let sel_col = cols.len() - 1;
                widgets::card(&mut cols[sel_col], "Selection", |ui| {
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
                                .filter(|b| b.control.contains("encoder") || b.control.starts_with("knob."))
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

        });
        if let Some(control) = clicked {
            app.press_control(&control);
        }
        if let Some(control) = prog_clicked {
            app.press_prog_control(&control);
        }
    });
}

/// The programming surface's card: a Fire drawn at scale `k`, or a pad grid.
fn prog_card(ui: &mut Ui, app: &App, pst: &Status, k: f32) -> Option<String> {
    let pmap = app.prog_mapping.clone();
    let info = app.settings.prog.as_ref().and_then(|p| p.device());
    let name = info.as_ref().map_or("Programming surface", |d| d.name);
    let title = if pst.locked {
        format!("{name} · programming keypad · locked")
    } else {
        format!("{name} · programming keypad")
    };
    let mut clicked = None;
    // Its own id space: the same pads exist on the main surface too.
    widgets::card(ui, &title, |ui| {
        ui.push_id("prog_surface", |ui| {
            if info.as_ref().is_some_and(|d| d.id == "akai-fire") {
                clicked = fire_surface(ui, pst, pmap.as_ref(), k);
            } else {
                let g = info.as_ref().and_then(|d| d.grid).unwrap_or((8, 8));
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width(420.0);
                        clicked = pad_grid(ui, pst, pmap.as_ref(), g);
                    });
                    ui.add_space(14.0);
                    ui.vertical(|ui| cmd_line_box(ui, pst));
                });
            }
        });
    });
    clicked
}

/// The Eos command line, as the keypad builds it.
fn cmd_line_box(ui: &mut Ui, st: &Status) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(6, 8, 12))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let empty = st.cmd_line.is_empty();
            let text = if empty {
                "Command line"
            } else {
                st.cmd_line.as_str()
            };
            // One line; scrolls sideways when it's longer than the box, and
            // keeps the end (what's being typed) in view.
            egui::ScrollArea::horizontal()
                .id_salt("cmd_line")
                .stick_to_right(true)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text).monospace().size(13.0).color(if empty {
                                FAINT
                            } else {
                                TEXT
                            }),
                        )
                        .extend(),
                    );
                });
        });
}

/// One of the Fire's buttons, lit as the surface shows it. Click to press.
fn hw_button(
    ui: &mut Ui,
    st: &Status,
    mapping: Option<&crate::mapping::Mapping>,
    control: &str,
    text: &str,
    size: egui::Vec2,
    clicked: &mut Option<String>,
) {
    let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let value = if st.locked {
        0
    } else {
        st.surface.get(control).copied().unwrap_or(0)
    };
    let mut fill = if value > 0 {
        palette_color(value).gamma_multiply(0.85)
    } else {
        CARD_HI
    };
    if resp.hovered() {
        fill = fill.gamma_multiply(1.15);
    }
    let p = ui.painter();
    p.rect_filled(r, egui::CornerRadius::same(5), fill);
    p.rect_stroke(
        r,
        egui::CornerRadius::same(5),
        egui::Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let ink = if value > 0 {
        egui::Color32::from_rgb(12, 14, 18)
    } else {
        DIM
    };
    p.text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional((size.y * 0.4).clamp(7.5, 10.5)),
        ink,
    );
    let bound = mapping
        .and_then(|m| m.bindings.iter().find(|b| b.control == control && !b.shift))
        .map(|b| b.label.clone().unwrap_or_else(|| b.action.describe()));
    // Buttons that change job on the attributes page.
    let bound = match st.pad_labels.get(control) {
        Some(l) if st.pad_mode == "attrs" => Some(l.clone()),
        _ => bound,
    };
    let tip = match bound {
        Some(b) => format!("{control}\n{b}"),
        None => format!("{control}\nnot mapped"),
    };
    if resp.on_hover_text(tip).clicked() {
        *clicked = Some(control.to_string());
    }
}

/// One of the surface's status lights, as it's lit, with what it shows.
fn status_light(
    ui: &mut Ui,
    st: &Status,
    mapping: Option<&crate::mapping::Mapping>,
    i: usize,
    size: egui::Vec2,
) {
    use crate::devices::Light;
    let (r, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let light = st.lights.get(i).copied().unwrap_or_default();
    let red = egui::Color32::from_rgb(255, 59, 48);
    let green = egui::Color32::from_rgb(52, 199, 89);
    let fill = match light {
        Light::Off => CARD_HI,
        Light::DullRed => red.gamma_multiply(0.35),
        Light::DullGreen => green.gamma_multiply(0.35),
        Light::Red => red,
        Light::Green => green,
    };
    let p = ui.painter();
    p.rect_filled(r, egui::CornerRadius::same(2), fill);
    p.rect_stroke(
        r,
        egui::CornerRadius::same(2),
        egui::Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let shows = mapping
        .and_then(|m| m.file.lights.get(i).copied())
        .unwrap_or_default();
    resp.on_hover_text(format!(
        "Status light {}\n{}\n(change it in Mapping options)",
        i + 1,
        shows.name()
    ));
}

/// One of the Fire's knobs: its printed name, what it's mapped to and the value.
/// A knob that also pushes (`push`) is clicked to press it, and the whole dial
/// flashes while it's pushed.
#[allow(clippy::too_many_arguments)]
fn hw_knob(
    ui: &mut Ui,
    st: &Status,
    mapping: Option<&crate::mapping::Mapping>,
    control: &str,
    printed: &str,
    radius: f32,
    push: Option<&str>,
    clicked: &mut Option<String>,
) {
    let bind = mapping.and_then(|m| m.bindings.iter().find(|b| b.control == control && !b.shift));
    let attr = (st.pad_mode == "attrs")
        .then(|| st.pad_labels.get(control))
        .flatten()
        .and_then(|l| l.split_once('|'));
    let (job, value) = match bind.map(|b| &b.action) {
        // Attributes page: the knob turns the Eos attribute shown on its pad.
        _ if attr.is_some() => {
            let (name, v) = attr.unwrap();
            (
                name.to_string(),
                if v.is_empty() {
                    "--".into()
                } else {
                    v.to_string()
                },
            )
        }
        Some(Action::Param { path, .. }) => (
            param_style(path).0,
            st.param_text
                .get(path)
                .cloned()
                .unwrap_or_else(|| "--".into()),
        ),
        Some(Action::BankUp | Action::BankDown) => ("Page".to_string(), st.page.to_string()),
        Some(a) => (a.describe(), String::new()),
        None => ("not mapped".to_string(), String::new()),
    };
    let touched = st
        .activity
        .get(control)
        .is_some_and(|t| t.elapsed().as_secs_f32() < 0.6);
    let w = radius * 2.0 + 26.0;
    ui.allocate_ui_with_layout(
        egui::vec2(w, radius * 2.0 + 44.0),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.set_width(w);
            let sense = if push.is_some() {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let (r, resp) = ui.allocate_exact_size(egui::vec2(radius * 2.0, radius * 2.0), sense);
            let pushed_at = push.and_then(|c| st.activity.get(c));
            let pushed = resp.is_pointer_button_down_on()
                || pushed_at.is_some_and(|t| t.elapsed() < PUSH_FLASH);
            if let Some(t) = pushed_at {
                if let Some(left) = PUSH_FLASH.checked_sub(t.elapsed()) {
                    ui.ctx().request_repaint_after(left);
                }
            }
            let p = ui.painter();
            let face = if pushed {
                ACCENT.gamma_multiply(0.55)
            } else if push.is_some() && resp.hovered() {
                egui::Color32::from_rgb(28, 31, 38)
            } else {
                egui::Color32::from_rgb(20, 22, 28)
            };
            p.circle_filled(r.center(), radius, face);
            p.circle_stroke(
                r.center(),
                radius,
                egui::Stroke::new(
                    if pushed { 3.0 } else { 2.0 },
                    if touched || pushed { ACCENT } else { BORDER },
                ),
            );
            p.circle_filled(r.center() - egui::vec2(0.0, radius * 0.62), 2.5, TEXT);
            if !value.is_empty() {
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    &value,
                    egui::FontId::monospace(11.0),
                    TEXT,
                );
            }
            let tip = match push {
                Some(pc) => {
                    let pjob = mapping
                        .and_then(|m| m.bindings.iter().find(|b| b.control == pc && !b.shift))
                        .map_or("not mapped".to_string(), |b| {
                            b.label.clone().unwrap_or_else(|| b.action.describe())
                        });
                    format!("{control}\n{job}\n\nClick to push ({pc}): {pjob}")
                }
                None => format!("{control}\n{job}"),
            };
            if resp.on_hover_text(tip).clicked() {
                if let Some(pc) = push {
                    *clicked = Some(pc.to_string());
                }
            }
            let t = (radius / 22.0).clamp(0.75, 1.0);
            ui.label(
                RichText::new(printed.to_uppercase())
                    .size(9.5 * t)
                    .color(FAINT),
            );
            ui.label(RichText::new(job).size(11.0 * t).color(DIM));
        },
    );
}

/// The Akai Fire as it sits on the desk: mode button and lights, knobs,
/// pattern, screen, browser, select and grid along the top; mute buttons beside
/// the pads; modes, shift / alt and transport along the bottom.
fn fire_surface(
    ui: &mut Ui,
    st: &Status,
    mapping: Option<&crate::mapping::Mapping>,
    k: f32,
) -> Option<String> {
    let mut clicked = None;
    // The top (knobs, screen, buttons) stays on one row, scaled down to fit
    // the card (using the row's full-size width from the last frame). Only
    // when that would get too small (beside another surface on a narrow
    // window) does it split onto two rows at scale `k`.
    let top_id = ui.scope_id().with("fire_top_w");
    let natural: Option<f32> = ui.data(|d| d.get_temp(top_id));
    let fit = natural.map_or(1.0, |n| (ui.available_width() / n).min(1.0));
    let compact = fit < 0.7 && k < 1.0;
    let k = if compact { k } else { fit.max(0.6) };
    let btn = egui::vec2(58.0, 26.0) * k;
    let small = egui::vec2(40.0, 26.0) * k;
    let gap = |x: f32| x * k;
    // ---- Top: modes, knobs, pattern, screen, browser, select, grid ---------
    // Left half: modes, knobs, pattern.
    let top_a = |ui: &mut Ui, clicked: &mut Option<String>| {
        ui.vertical(|ui| {
            // As the Fire lights them: Mixer = faders, User 1 = keypad,
            // User 2 = palettes / page overview. Channel isn't used.
            let lit = match st.pad_mode.as_str() {
                "" => 1,
                "keypad" | "attrs" => 2,
                _ => 3,
            };
            for (i, name) in ["CHANNEL", "MIXER", "USER 1", "USER 2"].iter().enumerate() {
                // Painted directly: a nested row here stretches to the
                // knobs' height.
                let fs = 9.5 * k.max(0.8);
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2(70.0 * k.max(0.8), fs + 4.0),
                    egui::Sense::hover(),
                );
                let c = if i == lit && !st.locked { RED } else { CARD_HI };
                ui.painter()
                    .circle_filled(egui::pos2(r.left() + 4.0, r.center().y), 3.5, c);
                ui.painter().text(
                    egui::pos2(r.left() + 13.0, r.center().y),
                    egui::Align2::LEFT_CENTER,
                    *name,
                    egui::FontId::proportional(fs),
                    if i == lit { TEXT } else { FAINT },
                );
            }
            ui.add_space(2.0);
            hw_button(ui, st, mapping, "button.bank", "MODE", small, clicked);
        });
        ui.add_space(gap(10.0));
        for (i, printed) in ["Volume", "Pan", "Filter", "Resonance"].iter().enumerate() {
            hw_knob(
                ui,
                st,
                mapping,
                &format!("knob.{}", i + 1),
                printed,
                22.0 * k,
                None,
                clicked,
            );
        }
        ui.add_space(gap(8.0));
        ui.vertical(|ui| {
            ui.label(RichText::new("PATTERN").size(9.5 * k.max(0.8)).color(FAINT));
            hw_button(ui, st, mapping, "button.pattern_up", "▲", small, clicked);
            hw_button(ui, st, mapping, "button.pattern_down", "▼", small, clicked);
        });
    };
    // Right half: screen, browser, select, grid.
    let top_b = |ui: &mut Ui, clicked: &mut Option<String>| {
        if st.screen.is_empty() {
            let (r, _) = ui.allocate_exact_size(egui::vec2(268.0, 140.0) * k, egui::Sense::hover());
            ui.painter()
                .rect_filled(r, 6.0, egui::Color32::from_rgb(6, 8, 12));
        } else {
            ui.scope(|ui| {
                ui.set_max_width(268.0 * k);
                screen_preview(ui, &st.screen);
            });
        }
        ui.add_space(gap(6.0));
        ui.vertical(|ui| {
            ui.add_space(gap(14.0));
            hw_button(ui, st, mapping, "button.browser", "BROWSER", btn, clicked);
        });
        ui.add_space(gap(6.0));
        hw_knob(
            ui,
            st,
            mapping,
            "knob.select",
            "Select",
            26.0 * k,
            Some("button.select"),
            clicked,
        );
        ui.add_space(gap(6.0));
        ui.vertical(|ui| {
            ui.label(RichText::new("GRID").size(9.5 * k.max(0.8)).color(FAINT));
            ui.horizontal(|ui| {
                hw_button(ui, st, mapping, "button.grid_left", "◀", small, clicked);
                hw_button(ui, st, mapping, "button.grid_right", "▶", small, clicked);
            });
        });
    };
    if compact {
        // Compact (beside another surface): two rows so it fits half the page.
        let a = ui
            .horizontal_top(|ui| top_a(ui, &mut clicked))
            .response
            .rect
            .width();
        ui.add_space(gap(8.0));
        let b = ui
            .horizontal_top(|ui| top_b(ui, &mut clicked))
            .response
            .rect
            .width();
        let natural = (a + b + gap(8.0) + ui.spacing().item_spacing.x) / k;
        ui.data_mut(|d| d.insert_temp(top_id, natural));
    } else {
        let row = ui.horizontal_top(|ui| {
            top_a(ui, &mut clicked);
            ui.add_space(gap(8.0));
            top_b(ui, &mut clicked);
        });
        // Remember how wide the row would be at full size.
        let natural = row.response.rect.width() / k;
        ui.data_mut(|d| d.insert_temp(top_id, natural));
    }
    ui.add_space(gap(12.0));
    // ---- Middle: mute / solo buttons beside the 4 x 16 pads ---------------
    let mute_w = 52.0 * k;
    let pads_w = ui.available_width() - mute_w - 8.0 * k.max(0.75) - 48.0;
    let cell = ((pads_w - 15.0 * 4.0) / 16.0).clamp(18.0, 34.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for i in 1..=4 {
                hw_button(
                    ui,
                    st,
                    mapping,
                    &format!("button.solo.{i}"),
                    &format!("MUTE {i}"),
                    egui::vec2(mute_w, cell),
                    &mut clicked,
                );
            }
        });
        ui.add_space(4.0);
        // The four status lights between the mutes and the pads.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for i in 0..4 {
                status_light(ui, st, mapping, i, egui::vec2(8.0 * k.max(0.75), cell));
            }
        });
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.set_max_width(16.0 * cell + 15.0 * 4.0);
            if let Some(c) = pad_grid(ui, st, mapping, (4, 16)) {
                clicked = Some(c);
            }
        });
    });
    ui.add_space(gap(12.0));
    // ---- Bottom: modes, shift / alt, transport -----------------------------
    ui.horizontal_wrapped(|ui| {
        for (c, t) in [
            ("button.step", "STEP"),
            ("button.note", "NOTE"),
            ("button.drum", "DRUM"),
            ("button.perform", "PERFORM"),
        ] {
            hw_button(ui, st, mapping, c, t, btn, &mut clicked);
        }
        ui.add_space(gap(14.0));
        for (c, t) in [("button.shift", "SHIFT"), ("button.alt", "ALT")] {
            hw_button(ui, st, mapping, c, t, btn, &mut clicked);
        }
        ui.add_space(gap(14.0));
        for (c, t) in [
            ("button.pattern", "PATTERN"),
            ("button.play", "▶ PLAY"),
            ("button.stop", "■ STOP"),
            ("button.rec", "● REC"),
        ] {
            hw_button(ui, st, mapping, c, t, btn, &mut clicked);
        }
    });
    if st.pad_mode == "keypad" {
        ui.add_space(gap(10.0));
        cmd_line_box(ui, st);
    }
    clicked
}

/// The Launchpad as it looks right now: top buttons, the 8x8 grid and the
/// side column, lit with the colours sent to the device. Click to press.
/// The surface's own screen (the Fire's OLED), pixel for pixel.
fn screen_preview(ui: &mut Ui, px: &[u8]) {
    use crate::screen::{H, W};
    let scale = (ui.available_width() / W as f32).floor().clamp(1.0, 2.0);
    let pad = 6.0;
    let size = egui::vec2(W as f32 * scale + pad * 2.0, H as f32 * scale + pad * 2.0);
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6.0, egui::Color32::from_rgb(6, 8, 12));
        p.rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(1.0, egui::Color32::from_gray(40)),
            egui::StrokeKind::Inside,
        );
        let lit = egui::Color32::from_rgb(214, 232, 255);
        let origin = rect.min + egui::vec2(pad, pad);
        for y in 0..H {
            let row = &px[y * W..(y + 1) * W];
            let mut x = 0;
            while x < W {
                if row[x] == 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < W && row[x] != 0 {
                    x += 1;
                }
                let r = egui::Rect::from_min_size(
                    origin + egui::vec2(start as f32 * scale, y as f32 * scale),
                    egui::vec2((x - start) as f32 * scale, scale),
                );
                p.rect_filled(r, 0.0, lit);
            }
        }
        resp.on_hover_text(
            "The surface's screen: page, cue and selection. Touch a knob to see its value.",
        );
    });
}

fn pad_grid(
    ui: &mut Ui,
    st: &Status,
    mapping: Option<&crate::mapping::Mapping>,
    grid: (u8, u8),
) -> Option<String> {
    // The Launchpad: 8x8 with round top and side buttons. Anything else: just the pads.
    let launchpad = grid == (8, 8);
    let (rows, cols) = if launchpad {
        (9, 9)
    } else {
        (grid.0 as usize, grid.1 as usize)
    };
    let gap = if launchpad { 6.0 } else { 4.0 };
    let fit = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let cell = fit.clamp(18.0, 40.0);
    let size = egui::vec2(
        cols as f32 * cell + (cols as f32 - 1.0) * gap,
        rows as f32 * cell + (rows as f32 - 1.0) * gap,
    );
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut clicked = None;
    // While the programming keypad shows, pads are its keys.
    let keypad = st.pad_mode == "keypad";
    let label_of = |c: &str| {
        if st.pad_mode == "attrs" && c.starts_with("pad.") {
            return st.pad_labels.get(c).cloned();
        }
        mapping
            .and_then(|m| {
                if keypad && c.starts_with("pad.") {
                    m.keypad_binding(c, grid.1)
                } else {
                    m.bindings.iter().find(|b| {
                        b.control == c && b.when != crate::mapping::Condition::Keypad && !b.shift
                    })
                }
            })
            .map(|b| b.label.clone().unwrap_or_else(|| b.action.describe()))
    };
    for row in 0..rows {
        for col in 0..cols {
            let control = match (row, col) {
                _ if !launchpad => format!("pad.{}.{}", rows - row, col + 1),
                (0, 8) => continue, // the logo corner
                (0, c) => format!("button.top.{}", c + 1),
                (r, 8) => format!("button.side.{r}"),
                (r, c) => format!("pad.{}.{}", 9 - r, c + 1),
            };
            let round = launchpad && (row == 0 || col == 8);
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
            let named = keypad || st.pad_mode == "attrs";
            if let (true, true, Some(text)) = (named, control.starts_with("pad."), &mapped) {
                // Key, attribute and softkey names, two short lines at most.
                let text = text.replacen(' ', "\n", 1);
                let size = if text.chars().count() <= 2 {
                    cell * 0.42
                } else {
                    cell * 0.24
                };
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(size),
                    egui::Color32::from_rgb(12, 14, 18),
                );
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
        let prog = app.settings.prog.clone();
        let sub = if prog.is_some() {
            "Connect your surfaces to Eos with one click."
        } else {
            "Connect your surface to Eos with one click."
        };
        ui.label(RichText::new(sub).color(DIM));
        ui.add_space(24.0);

        let ready = app.ready();
        // (state, text): state 0 = fine, 1 = will run without it, 2 = missing.
        // The bool marks a heading.
        let mut rows: Vec<(u8, String, bool)> = Vec::new();
        let mut prog_missing = false;
        let port_ok = |p: &Option<String>| p.as_ref().is_some_and(|p| app.ports_in.contains(p));
        let device = app.device().map(|d| d.name.to_string());
        if prog.is_some() {
            rows.push((0, "Main surface".into(), true));
        }
        rows.push((
            if device.is_some() { 0 } else { 2 },
            format!("Surface: {}", device.unwrap_or_else(|| "not chosen".into())),
            false,
        ));
        rows.push((
            if port_ok(&app.settings.midi_in) { 0 } else { 2 },
            format!(
                "MIDI: {}",
                app.settings
                    .midi_in
                    .clone()
                    .unwrap_or_else(|| "not found".into())
            ),
            false,
        ));
        rows.push((
            if app.mapping.is_some() { 0 } else { 2 },
            format!("Mapping: {}", app.mapping_src.label()),
            false,
        ));
        if let Some(p) = &prog {
            rows.push((0, "Programming surface".into(), true));
            let name = p.device().map(|d| d.name.to_string());
            rows.push((
                if name.is_some() { 0 } else { 1 },
                format!("Surface: {}", name.unwrap_or_else(|| "not chosen".into())),
                false,
            ));
            // The bridge runs without it (it's added on the next start).
            prog_missing = !port_ok(&p.midi_in);
            rows.push((
                if port_ok(&p.midi_in) { 0 } else { 1 },
                format!(
                    "MIDI: {}",
                    p.midi_in.clone().unwrap_or_else(|| "not found".into())
                ),
                false,
            ));
            let map = p
                .mapping
                .as_ref()
                .and_then(|m| m.file_stem())
                .map_or("Built-in default".to_string(), |m| {
                    m.to_string_lossy().into_owned()
                });
            rows.push((0, format!("Mapping: {map}"), false));
            rows.push((0, "Console".into(), true));
        }
        rows.push((
            0,
            format!(
                "Eos: {}:{}",
                app.settings.eos.host, app.settings.eos.send_port
            ),
            false,
        ));
        egui::Frame::new()
            .fill(CARD)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(egui::CornerRadius::same(RADIUS))
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_width(420.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                for (i, (state, text, heading)) in rows.into_iter().enumerate() {
                    if heading {
                        if i > 0 {
                            ui.add_space(8.0);
                        }
                        ui.label(
                            RichText::new(text.to_uppercase())
                                .size(11.0)
                                .strong()
                                .color(DIM),
                        );
                        continue;
                    }
                    ui.horizontal(|ui| {
                        let (icon, col) = match state {
                            0 => ("✔", GREEN),
                            1 => ("⚠", ACCENT),
                            _ => ("✖", RED),
                        };
                        ui.label(RichText::new(icon).color(col).strong());
                        ui.label(RichText::new(text).color(TEXT));
                    });
                }
                if prog_missing {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "The bridge starts without the programming surface. Plug it in and restart the bridge to add it.",
                        )
                        .size(12.0)
                        .color(FAINT),
                    );
                }
                });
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
        let short = if rest.starts_with("knob.") {
            // Fire knobs go by their printed names (the mapping's labels).
            bind.label
                .clone()
                .unwrap_or_else(|| rest.replace("knob.", "K"))
        } else {
            rest.replace("encoder.top.", "T")
                .replace("encoder.right.", "R")
                .replace("encoder.", "")
                .replace("fader.", "F")
        };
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
