//! Mapping screen: pick, edit, learn and save `.eosmap` mappings.

use egui::{RichText, Ui};

use super::theme::*;
use super::{live, widgets, App, LearnTarget};
use crate::devices::{palette, ControlEvent, EventKind};
use crate::engine::Status;
use crate::mapping::{Action, Binding, Condition};
use crate::settings::{self, MappingSource, MAPPING_EXT};

const KINDS: &[&str] = &[
    "Fader",
    "Bump",
    "GO",
    "Stop / Back",
    "Eos key",
    "Parameter",
    "Bank up",
    "Bank down",
    "Sub",
    "Macro",
    "Command line",
    "Raw OSC",
    "Fader pad",
    "Pad mode",
];

const MODES: &[&str] = &["cp", "fp", "bp", "ip", "preset", "pages"];

const COMMON_PARAMS: &[&str] = &[
    "pan",
    "tilt",
    "zoom",
    "color/hue",
    "color/sat",
    "ctc",
    "edge",
    "iris",
    "focus",
    "intens",
];

fn kind_of(a: &Action) -> usize {
    match a {
        Action::Fader(_) => 0,
        Action::Bump(_) => 1,
        Action::Key(k) if k == "go_0" => 2,
        Action::Key(k) if k == "stop" => 3,
        Action::Key(_) => 4,
        Action::Param { .. } => 5,
        Action::BankUp => 6,
        Action::BankDown => 7,
        Action::Sub(_) => 8,
        Action::Macro(_) => 9,
        Action::Cmd(_) => 10,
        Action::Osc { .. } => 11,
        Action::FaderStep { .. } => 12,
        Action::Mode { .. } => 13,
    }
}

fn default_action(kind: usize) -> Action {
    match kind {
        0 => Action::Fader(1),
        1 => Action::Bump(1),
        2 => Action::Key("go_0".into()),
        3 => Action::Key("stop".into()),
        4 => Action::Key("clear_cmd".into()),
        5 => Action::Param {
            path: "pan".into(),
            step: 0.015,
        },
        6 => Action::BankUp,
        7 => Action::BankDown,
        8 => Action::Sub(1),
        9 => Action::Macro(1),
        10 => Action::Cmd("Chan 1 Full Enter".into()),
        13 => Action::Mode {
            mode: "cp".into(),
            hold: false,
        },
        12 => Action::FaderStep {
            fader: 1,
            step: 8,
            steps: 8,
        },
        _ => Action::Osc {
            addr: "/eos/".into(),
            args: vec![],
        },
    }
}

/// Called when learn mode catches a control.
pub fn apply_learned(app: &mut App, target: LearnTarget, ev: ControlEvent) {
    let Some(info) = app.device() else { return };
    let dev = (info.build)();
    let Some(m) = app.mapping.as_mut() else {
        return;
    };
    match target {
        LearnTarget::Existing(i) => {
            if let Some(b) = m.bindings.get_mut(i) {
                b.control = ev.control.clone();
                b.motor = dev.is_motor(&ev.control);
            }
            app.toast(format!("Assigned {}", ev.control), GREEN);
        }
        LearnTarget::LockSequence => return,
        LearnTarget::New => {
            if let Some(i) = m.bindings.iter().position(|b| b.control == ev.control) {
                app.selected = Some(i);
                app.toast(
                    format!("{} is already mapped; selected it", ev.control),
                    ACCENT,
                );
                return;
            }
            let action = match ev.kind {
                EventKind::Absolute(_) => {
                    let next = (1..)
                        .find(|n| !m.bindings.iter().any(|b| b.action == Action::Fader(*n)))
                        .unwrap_or(1);
                    Action::Fader(next)
                }
                EventKind::Encoder(_) | EventKind::Turn(_) => Action::Param {
                    path: "pan".into(),
                    step: 0.015,
                },
                _ => Action::Key("go_0".into()),
            };
            m.bindings.push(Binding {
                control: ev.control.clone(),
                label: None,
                action,
                pickup: true,
                motor: dev.is_motor(&ev.control),
                when: Condition::Always,
                color: None,
                color_active: None,
                shift: false,
            });
            app.selected = Some(m.bindings.len() - 1);
            app.toast(format!("Added {}", ev.control), GREEN);
        }
    }
    app.mapping_dirty = true;
    app.push_mapping_live();
}

pub fn show(app: &mut App, ui: &mut Ui, st: &Status) {
    widgets::screen_title(
        ui,
        "Mapping",
        "Choose what every fader, knob and button does. Edits apply live; save to keep them.",
    );

    let Some(info) = app.device() else {
        live::banner(ui, ACCENT, "Choose your hardware in Setup first", "");
        return;
    };
    let is_launchpad = info.id.starts_with("launchpad");
    let has_shift = (info.build)().knows("button.shift");

    header(app, ui, info.id);
    ui.add_space(10.0);

    if let Some(err) = app.mapping_error.clone() {
        live::banner(ui, RED, "This mapping has a problem", &err);
        ui.add_space(8.0);
        if ui.button("Use the built-in default instead").clicked() {
            app.settings.mapping = None;
            app.save_settings();
            app.load_mapping();
        }
        return;
    }
    if app.learn.is_some() {
        live::banner(
            ui,
            ACCENT,
            "Learning: move or press a control on your surface",
            "Press Esc to cancel.",
        );
        ui.add_space(10.0);
    }
    if app.mapping.is_none() {
        return;
    }

    let avail = ui.available_height();
    ui.columns(2, |cols| {
        list(app, &mut cols[0], st, avail);
        editor(app, &mut cols[1], is_launchpad, has_shift);
    });
}

fn header(app: &mut App, ui: &mut Ui, device_id: &str) {
    ui.horizontal(|ui| {
        let files = settings::list_mappings(device_id);
        let mut choose: Option<Option<std::path::PathBuf>> = None;
        let current = format!(
            "{}{}",
            app.mapping_src.label(),
            if app.mapping_dirty {
                "  •  unsaved"
            } else {
                ""
            }
        );
        egui::ComboBox::from_id_salt("mapping_pick")
            .width(260.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        matches!(app.mapping_src, MappingSource::BuiltIn(_)),
                        "Built-in default",
                    )
                    .clicked()
                {
                    choose = Some(None);
                }
                for (path, file) in &files {
                    let name = if file.name.is_empty() {
                        path.file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    } else {
                        file.name.clone()
                    };
                    let sel = app.mapping_src == MappingSource::File(path.clone());
                    if ui.selectable_label(sel, name).clicked() {
                        choose = Some(Some(path.clone()));
                    }
                }
            });
        if let Some(c) = choose {
            app.settings.mapping = c;
            app.save_settings();
            app.load_mapping();
        }

        let can_save = matches!(app.mapping_src, MappingSource::File(_));
        if ui
            .add_enabled(can_save && app.mapping_dirty, egui::Button::new("💾  Save"))
            .clicked()
        {
            save(app, None);
        }
        ui.add(
            egui::TextEdit::singleline(&mut app.save_as_name)
                .hint_text("New mapping name")
                .desired_width(170.0),
        );
        if ui
            .add_enabled(
                !app.save_as_name.trim().is_empty(),
                egui::Button::new("Save as"),
            )
            .clicked()
        {
            let name = app.save_as_name.trim().to_string();
            save(app, Some(name));
            app.save_as_name.clear();
        }
        if app.mapping_dirty && ui.button("↺  Revert").clicked() {
            app.load_mapping();
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.learn == Some(LearnTarget::New) {
                if ui.button("Cancel learn").clicked() {
                    app.cancel_learn();
                }
            } else if widgets::big_button(ui, "✚  Learn new", ACCENT).clicked() {
                app.begin_learn(LearnTarget::New);
            }
        });
    });
}

fn save(app: &mut App, new_name: Option<String>) {
    let Some(m) = app.mapping.as_mut() else {
        return;
    };
    let path = match (&new_name, &app.mapping_src) {
        (Some(name), _) => {
            let safe: String = name
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            m.file.name = name.clone();
            settings::mappings_dir().join(format!("{}.{MAPPING_EXT}", safe.trim()))
        }
        (None, MappingSource::File(p)) => p.clone(),
        (None, MappingSource::BuiltIn(_)) => return,
    };
    match settings::save_mapping(&path, &m.to_file()) {
        Ok(()) => {
            app.mapping_dirty = false;
            app.mapping_src = MappingSource::File(path.clone());
            app.settings.mapping = Some(path.clone());
            app.save_settings();
            app.toast(format!("Saved {}", path.display()), GREEN);
        }
        Err(e) => app.toast(format!("Save failed: {e:#}"), RED),
    }
}

fn list(app: &mut App, ui: &mut Ui, st: &Status, avail: f32) {
    widgets::card(ui, "Controls", |ui| {
        egui::ScrollArea::vertical()
            .id_salt("bind_list")
            .max_height(avail - 60.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let Some(m) = app.mapping.as_ref() else {
                    return;
                };
                let mut clicked = None;
                for (i, b) in m.bindings.iter().enumerate() {
                    let active = st
                        .activity
                        .get(&b.control)
                        .map(|t| t.elapsed().as_secs_f32())
                        .unwrap_or(9.0);
                    let glow = (1.0 - active / 1.2).max(0.0);
                    if glow > 0.0 {
                        ui.ctx().request_repaint();
                    }
                    let selected = app.selected == Some(i);
                    let fill = if selected { CARD_HI } else { CARD }
                        .lerp_to_gamma(ACCENT.gamma_multiply(0.35), glow);
                    let resp = egui::Frame::new()
                        .fill(fill)
                        .stroke(egui::Stroke::new(
                            1.0,
                            if selected {
                                ACCENT.gamma_multiply(0.7)
                            } else {
                                BORDER
                            },
                        ))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if let Some(c) = b.color {
                                    let (r, _) = ui.allocate_exact_size(
                                        egui::vec2(10.0, 10.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter()
                                        .circle_filled(r.center(), 5.0, palette_color(c));
                                }
                                ui.label(RichText::new(&b.control).monospace().color(ACCENT));
                                ui.label(RichText::new("→").color(FAINT));
                                ui.label(
                                    RichText::new(
                                        b.label.clone().unwrap_or_else(|| b.action.describe()),
                                    )
                                    .color(TEXT),
                                );
                                if b.when == Condition::FixtureSelected {
                                    ui.label(RichText::new("fixtures").size(11.0).color(BLUE));
                                }
                            });
                        })
                        .response;
                    let resp = ui.interact(
                        resp.rect,
                        ui.scope_id().with(("bind_row", i)),
                        egui::Sense::click(),
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
                if let Some(i) = clicked {
                    app.selected = Some(i);
                }
                if m.bindings.is_empty() {
                    ui.label(
                        RichText::new(
                            "Nothing mapped yet. Press \"Learn new\" and touch a control.",
                        )
                        .color(FAINT),
                    );
                }
            });
    });
}

fn editor(app: &mut App, ui: &mut Ui, is_launchpad: bool, has_shift: bool) {
    let idx = app
        .selected
        .filter(|i| app.mapping.as_ref().is_some_and(|m| *i < m.bindings.len()));
    let Some(i) = idx else {
        options(app, ui);
        return;
    };
    let mut b = app.mapping.as_ref().unwrap().bindings[i].clone();
    let original = format!("{b:?}");
    let mut delete = false;
    let mut learn = false;

    widgets::card(ui, "Edit control", |ui| {
        egui::Grid::new("edit")
            .num_columns(2)
            .spacing([14.0, 10.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Control").color(DIM));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&b.control)
                            .monospace()
                            .size(15.0)
                            .color(ACCENT),
                    );
                    let learning = app.learn == Some(LearnTarget::Existing(i));
                    if ui
                        .button(if learning { "Listening..." } else { "Learn" })
                        .clicked()
                    {
                        learn = true;
                    }
                });
                ui.end_row();

                ui.label(RichText::new("Label").color(DIM));
                let mut label = b.label.clone().unwrap_or_default();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut label)
                            .hint_text("optional")
                            .desired_width(200.0),
                    )
                    .changed()
                {
                    b.label = (!label.trim().is_empty()).then_some(label);
                }
                ui.end_row();

                ui.label(RichText::new("Does").color(DIM));
                let mut kind = kind_of(&b.action);
                egui::ComboBox::from_id_salt("kind")
                    .width(200.0)
                    .selected_text(KINDS[kind])
                    .show_ui(ui, |ui| {
                        for (k, name) in KINDS.iter().enumerate() {
                            ui.selectable_value(&mut kind, k, *name);
                        }
                    });
                if kind != kind_of(&b.action) {
                    b.action = default_action(kind);
                }
                ui.end_row();

                action_fields(ui, &mut b.action);

                ui.label(RichText::new("Active").color(DIM));
                egui::ComboBox::from_id_salt("when")
                    .width(200.0)
                    .selected_text(match b.when {
                        Condition::Always => "Always",
                        Condition::FixtureSelected => "Only with fixtures selected",
                        Condition::NothingSelected => "Only with nothing selected",
                        Condition::Keypad => "Programming keypad",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut b.when, Condition::Always, "Always");
                        ui.selectable_value(
                            &mut b.when,
                            Condition::FixtureSelected,
                            "Only with fixtures selected",
                        );
                        ui.selectable_value(
                            &mut b.when,
                            Condition::NothingSelected,
                            "Only with nothing selected",
                        );
                        if b.control.starts_with("pad.") {
                            ui.selectable_value(
                                &mut b.when,
                                Condition::Keypad,
                                "Programming keypad",
                            );
                        }
                    });
                ui.end_row();

                if has_shift {
                    ui.label(RichText::new("Shift").color(DIM));
                    ui.checkbox(&mut b.shift, "Only while SHIFT is held");
                    ui.end_row();
                }

                if matches!(b.action, Action::Fader(_)) && !b.motor {
                    ui.label(RichText::new("Pickup").color(DIM));
                    ui.checkbox(&mut b.pickup, "Wait until the fader reaches the Eos level");
                    ui.end_row();
                }

                if is_launchpad {
                    let strip = matches!(b.action, Action::FaderStep { .. });
                    let (c1, c2) = if strip {
                        ("Fader colour", "Top pad")
                    } else {
                        ("Colour", "When pressed")
                    };
                    ui.label(RichText::new(c1).color(DIM));
                    colour_picker(ui, "c1", &mut b.color);
                    ui.end_row();
                    ui.label(RichText::new(c2).color(DIM));
                    colour_picker(ui, "c2", &mut b.color_active);
                    ui.end_row();
                    if strip {
                        ui.label("");
                        ui.label(
                            RichText::new("Colours apply to every pad of this fader.")
                                .size(12.0)
                                .color(FAINT),
                        );
                        ui.end_row();
                    }
                }
            });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("🗑  Remove").color(RED)).clicked() {
                delete = true;
            }
            if ui.button("Done").clicked() {
                app.selected = None;
            }
        });
    });

    if learn {
        app.begin_learn(LearnTarget::Existing(i));
    }
    let m = app.mapping.as_mut().unwrap();
    if delete {
        m.bindings.remove(i);
        app.selected = None;
        app.mapping_dirty = true;
        app.push_mapping_live();
    } else if format!("{b:?}") != original {
        // A pad of a virtual fader: its colours belong to the whole fader.
        if let Action::FaderStep { fader, .. } = b.action {
            for other in m.bindings.iter_mut() {
                if matches!(other.action, Action::FaderStep { fader: f, .. } if f == fader) {
                    other.color = b.color;
                    other.color_active = b.color_active;
                }
            }
        }
        m.bindings[i] = b;
        app.mapping_dirty = true;
        app.push_mapping_live();
    }
}

fn num(ui: &mut Ui, label: &str, n: &mut u32) {
    ui.label(RichText::new(label).color(DIM));
    ui.add(egui::DragValue::new(n).range(1..=9999));
    ui.end_row();
}

fn action_fields(ui: &mut Ui, a: &mut Action) {
    match a {
        Action::Fader(n) | Action::Bump(n) => num(ui, "Fader", n),
        Action::FaderStep { fader, step, steps } => {
            num(ui, "Fader", fader);
            ui.label(RichText::new("Pad").color(DIM));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(step).range(1..=*steps));
                ui.label(RichText::new("of").color(DIM));
                ui.add(egui::DragValue::new(steps).range(1..=16));
                let (level, _) = Action::step_levels(*step, *steps);
                ui.label(RichText::new(format!("sets {:.0}%", level * 100.0)).color(FAINT));
            });
            ui.end_row();
        }
        Action::Mode { mode, hold } => {
            ui.label(RichText::new("Shows").color(DIM));
            egui::ComboBox::from_id_salt("mode_pick")
                .selected_text(crate::mapping::mode_name(mode))
                .show_ui(ui, |ui| {
                    for m in MODES {
                        if ui
                            .selectable_label(mode == m, crate::mapping::mode_name(m))
                            .clicked()
                        {
                            *mode = m.to_string();
                        }
                    }
                });
            ui.end_row();
            ui.label(RichText::new("Button").color(DIM));
            ui.horizontal(|ui| {
                if ui.selectable_label(!*hold, "Press to toggle").clicked() {
                    *hold = false;
                }
                if ui.selectable_label(*hold, "Hold").clicked() {
                    *hold = true;
                }
            });
            ui.end_row();
        }
        Action::Sub(n) => num(ui, "Sub", n),
        Action::Macro(n) => num(ui, "Macro", n),
        Action::Key(k) if k != "go_0" && k != "stop" => {
            ui.label(RichText::new("Key name").color(DIM));
            ui.add(
                egui::TextEdit::singleline(k)
                    .hint_text("e.g. clear_cmd, record, at")
                    .desired_width(200.0),
            );
            ui.end_row();
        }
        Action::Cmd(c) => {
            ui.label(RichText::new("Command").color(DIM));
            ui.add(egui::TextEdit::singleline(c).desired_width(240.0));
            ui.end_row();
        }
        Action::Param { path, step } => {
            ui.label(RichText::new("Parameter").color(DIM));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(path).desired_width(120.0));
                egui::ComboBox::from_id_salt("param_pick")
                    .width(30.0)
                    .selected_text("")
                    .show_ui(ui, |ui| {
                        for p in COMMON_PARAMS {
                            if ui.selectable_label(path == p, *p).clicked() {
                                *path = p.to_string();
                            }
                        }
                    });
            });
            ui.end_row();
            ui.label(RichText::new("Wheel").color(DIM));
            ui.horizontal(|ui| {
                if ui.selectable_label(*step >= 0.01, "Coarse").clicked() {
                    *step = 0.015;
                }
                if ui.selectable_label(*step < 0.01, "Fine").clicked() {
                    *step = 0.003;
                }
            });
            ui.end_row();
        }
        Action::Osc { addr, args } => {
            ui.label(RichText::new("OSC address").color(DIM));
            ui.add(egui::TextEdit::singleline(addr).desired_width(240.0));
            ui.end_row();
            if !args.is_empty() {
                ui.label(RichText::new("Arguments").color(DIM));
                ui.label(RichText::new(format!("{args:?}")).monospace().color(FAINT));
                ui.end_row();
            }
        }
        _ => {}
    }
}

fn colour_picker(ui: &mut Ui, id: &str, c: &mut Option<u8>) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        ui.painter().rect_filled(
            r,
            egui::CornerRadius::same(4),
            c.map(palette_color).unwrap_or(TRACK),
        );
        let text = match c {
            None => "none".to_string(),
            Some(v) => palette::NAMED
                .iter()
                .find(|(_, x)| x == v)
                .map(|(n, _)| n.to_string())
                .unwrap_or_else(|| v.to_string()),
        };
        egui::ComboBox::from_id_salt(id)
            .width(140.0)
            .selected_text(text)
            .show_ui(ui, |ui| {
                if ui.selectable_label(c.is_none(), "none").clicked() {
                    *c = None;
                }
                for (name, v) in palette::NAMED {
                    ui.horizontal(|ui| {
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(r, egui::CornerRadius::same(3), palette_color(*v));
                        if ui.selectable_label(*c == Some(*v), *name).clicked() {
                            *c = Some(*v);
                        }
                    });
                }
            });
        let mut v = c.unwrap_or(0) as i32;
        if ui
            .add(egui::DragValue::new(&mut v).range(0..=127))
            .changed()
        {
            *c = Some(v as u8);
        }
    });
}

fn options(app: &mut App, ui: &mut Ui) {
    let mut calibrate_clicked = false;
    let recording = app.learn == Some(LearnTarget::LockSequence);
    let mut record_clicked = false;
    let calibrating_now = app.calibrating;
    let Some(m) = app.mapping.as_mut() else {
        return;
    };
    let app_calibrating = calibrating_now;
    let before = format!(
        "{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
        m.file.lights,
        m.file.behaviour,
        m.file.fader_bank,
        m.file.feedback,
        m.file.travel,
        m.file.lock,
        m.file.keypad
    );
    widgets::card(ui, "Mapping options", |ui| {
        ui.label(RichText::new("Select a control on the left to edit it.").color(FAINT));
        ui.add_space(8.0);
        egui::Grid::new("opts").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
            ui.label(RichText::new("Name").color(DIM));
            ui.add(egui::TextEdit::singleline(&mut m.file.name).desired_width(220.0));
            ui.end_row();
            ui.label(RichText::new("Faders in Eos bank").color(DIM));
            ui.add(egui::DragValue::new(&mut m.file.fader_bank.count).range(1..=100));
            ui.end_row();
            ui.label(RichText::new("Pickup tolerance").color(DIM));
            ui.add(egui::Slider::new(&mut m.file.behaviour.pickup_tolerance, 0.005..=0.15).fixed_decimals(3));
            ui.end_row();
            ui.label(RichText::new("Motor resync after paging").color(DIM));
            ui.add(egui::DragValue::new(&mut m.file.behaviour.page_sync_delay_ms).range(0..=2000).suffix(" ms"));
            ui.end_row();
            ui.label(RichText::new("Fader calibration").color(DIM));
            ui.vertical(|ui| {
                if ui.button(if app_calibrating { "✔  Done" } else { "Calibrate faders" }).clicked() {
                    calibrate_clicked = true;
                }
                if app_calibrating {
                    ui.label(RichText::new("Move each fader that misbehaves all the way down and all the way up, then press Done.").size(12.5).color(ACCENT));
                }
                let mut remove = None;
                for (c, [lo, hi]) in &m.file.travel {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{c}: {lo}-{hi}")).monospace().color(TEXT));
                        if ui.small_button("Reset").clicked() {
                            remove = Some(c.clone());
                        }
                    });
                }
                if let Some(c) = remove {
                    m.file.travel.remove(&c);
                }
            });
            ui.end_row();
            ui.label(RichText::new("On quit").color(DIM));
            ui.vertical(|ui| {
                ui.checkbox(&mut m.file.behaviour.zero_motors_on_exit, "Move motor faders to zero");
                ui.checkbox(&mut m.file.behaviour.zero_eos_faders_on_exit, "Also set Eos faders to zero (blacks them out)");
            });
            ui.end_row();
            ui.label(RichText::new("Surface lock").color(DIM));
            ui.vertical(|ui| lock_options(ui, &mut m.file.lock, recording, &mut record_clicked));
            ui.end_row();
            // The Fire's wide grid can put the number pad on either side.
            if m.file.device == "akai-fire" && m.bindings.iter().any(|b| b.when == crate::mapping::Condition::Keypad) {
                use crate::mapping::KeypadSide;
                ui.label(RichText::new("Programming keypad").color(DIM));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Number pad on the").color(DIM));
                    ui.selectable_value(&mut m.file.keypad.side, KeypadSide::Left, "Left");
                    ui.selectable_value(&mut m.file.keypad.side, KeypadSide::Right, "Right");
                });
                ui.end_row();
            }
            // Launchpad: the keypad toggled by a button chord.
            if !m.file.keypad.chord.is_empty() {
                ui.label(RichText::new("Programming keypad").color(DIM));
                ui.vertical(|ui| {
                    let chord = m
                        .file
                        .keypad
                        .chord
                        .iter()
                        .map(|c| c.trim_start_matches("button.").replace('.', " "))
                        .collect::<Vec<_>>()
                        .join(" + ");
                    ui.label(RichText::new(format!("Press {chord} together to show or hide it. While it shows:")).size(12.5).color(DIM));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{chord} light")).color(DIM));
                        let was = m.file.keypad.color_value();
                        let mut c = Some(was);
                        colour_picker(ui, "keypad_chord_colour", &mut c);
                        let now = c.unwrap_or(0);
                        if now != was {
                            m.file.keypad.color = Some(toml::Value::Integer(now as i64));
                        }
                    });
                    let mut off = !m.file.keypad.keep_modes;
                    ui.checkbox(&mut off, "Turn the other mode buttons off (palettes, fader pages): dark and ignored until the keypad is hidden");
                    m.file.keypad.keep_modes = !off;
                });
                ui.end_row();
            }
            // Status lights (the Fire's lights beside the mute buttons).
            let lights = crate::devices::find(&m.file.device).map_or(0, |d| (d.build)().status_lights());
            if lights > 0 {
                use crate::mapping::StatusLight;
                ui.label(RichText::new("Status lights").color(DIM));
                ui.vertical(|ui| {
                    for i in 0..lights {
                        let mut l = m.file.lights.get(i).copied().unwrap_or_default();
                        let was = l;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Light {}", i + 1)).color(DIM));
                            egui::ComboBox::from_id_salt(("status_light", i))
                                .selected_text(l.name())
                                .width(180.0)
                                .show_ui(ui, |ui| {
                                    for k in StatusLight::ALL {
                                        ui.selectable_value(&mut l, k, k.name());
                                    }
                                });
                        });
                        if l != was {
                            m.file.lights.resize(lights.max(m.file.lights.len()), StatusLight::Off);
                            m.file.lights[i] = l;
                        }
                    }
                });
                ui.end_row();
            }
        });
    });
    let after = format!(
        "{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
        m.file.lights,
        m.file.behaviour,
        m.file.fader_bank,
        m.file.feedback,
        m.file.travel,
        m.file.lock,
        m.file.keypad
    );
    if before != after {
        app.mapping_dirty = true;
        app.push_mapping_live();
    }
    if record_clicked {
        if recording {
            app.cancel_learn();
        } else {
            if let Some(m) = app.mapping.as_mut() {
                m.file.lock.sequence.clear();
            }
            app.begin_learn(LearnTarget::LockSequence);
        }
    }
    if calibrate_clicked {
        if app.calibrating {
            app.finish_calibration();
        } else {
            app.start_calibration();
        }
    }
}

/// Lock settings: the button sequence, its timing and the icon's gradient.
fn lock_options(
    ui: &mut Ui,
    lock: &mut crate::mapping::LockCfg,
    recording: bool,
    record: &mut bool,
) {
    use crate::mapping::{parse_hex, to_hex};
    let seq = if lock.sequence.is_empty() {
        "No sequence yet: lock from the top bar only".to_string()
    } else {
        lock.sequence.join("  →  ")
    };
    ui.label(RichText::new(seq).monospace().color(TEXT));
    ui.horizontal(|ui| {
        if ui
            .button(if recording {
                "✔  Done"
            } else {
                "Record sequence"
            })
            .clicked()
        {
            *record = true;
        }
        if !recording && !lock.sequence.is_empty() && ui.small_button("Clear").clicked() {
            lock.sequence.clear();
        }
    });
    if recording {
        ui.label(
            RichText::new("Press the buttons on your surface in order, then press Done. The same sequence locks and unlocks.")
                .size(12.5)
                .color(ACCENT),
        );
    }
    ui.checkbox(
        &mut lock.follow_eos,
        "Lock and unlock with the console (Shift+Escape on Eos)",
    );
    ui.checkbox(&mut lock.lock_eos, "Locking here also locks the console");
    ui.horizontal(|ui| {
        ui.label(RichText::new("Each press within").color(DIM));
        ui.add(
            egui::DragValue::new(&mut lock.window_ms)
                .range(300..=10000)
                .suffix(" ms"),
        );
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Lock icon gradient").color(DIM));
        let mut remove = None;
        for (i, c) in lock.colors.iter_mut().enumerate() {
            let mut rgb = parse_hex(c).unwrap_or([255, 255, 255]);
            let r = ui.color_edit_button_srgb(&mut rgb);
            if r.changed() {
                *c = to_hex(rgb);
            }
            if r.secondary_clicked() {
                remove = Some(i);
            }
        }
        if let Some(i) = remove.filter(|_| lock.colors.len() > 1) {
            lock.colors.remove(i);
        }
        if lock.colors.len() < 6
            && ui
                .small_button("+")
                .on_hover_text("Add a colour (right-click one to remove it)")
                .clicked()
        {
            let last = lock
                .colors
                .last()
                .cloned()
                .unwrap_or_else(|| "#ffffff".into());
            lock.colors.push(last);
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Gradient speed").color(DIM));
        ui.add(egui::Slider::new(&mut lock.speed, 0.0..=2.0).fixed_decimals(2));
    });
}
