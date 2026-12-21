//! Setup screen: Eos connection, hardware and ports, startup behaviour.

use egui::{RichText, Ui};

use super::theme::*;
use super::{live, widgets, App};
use crate::devices::COMING_SOON;
use crate::mapping::Transport;

pub fn show(app: &mut App, ui: &mut Ui) {
    let before = app.settings.clone();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            widgets::screen_title(ui, "Setup", "Changes save automatically.");
            if app.needs_restart() {
                live::banner(
                    ui,
                    ACCENT,
                    "Restart the bridge to use the new connection settings",
                    "Press RESTART at the top right.",
                );
                ui.add_space(12.0);
            }

            ui.columns(2, |cols| {
                // ---- Surface ---------------------------------------------------
                widgets::card(&mut cols[0], "Hardware", |ui| {
                    ui.label(RichText::new("Control surface").color(DIM));
                    let current = app.device().map(|d| d.name).unwrap_or("Choose...");
                    let mut chosen: Option<&'static str> = None;
                    egui::ComboBox::from_id_salt("device")
                        .width(ui.available_width())
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for d in &app.devices {
                                let sel = app.settings.device.as_deref() == Some(d.id);
                                if ui.selectable_label(sel, d.name).clicked() {
                                    chosen = Some(d.id);
                                }
                            }
                            for name in COMING_SOON {
                                ui.add_enabled(
                                    false,
                                    egui::Button::selectable(
                                        false,
                                        format!("{name}  (coming soon)"),
                                    ),
                                );
                            }
                        });
                    if let Some(id) = chosen {
                        if app.settings.device.as_deref() != Some(id) {
                            app.settings.device = Some(id.to_string());
                            app.settings.mapping = None;
                            app.settings.midi_in = None;
                            app.settings.midi_out = None;
                            app.fill_missing_ports();
                            app.load_mapping();
                        }
                    }
                    ui.add_space(8.0);

                    port_combo(
                        ui,
                        "MIDI input",
                        "midi_in",
                        &app.ports_in.clone(),
                        &mut app.settings.midi_in,
                    );
                    port_combo(
                        ui,
                        "MIDI output",
                        "midi_out",
                        &app.ports_out.clone(),
                        &mut app.settings.midi_out,
                    );

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("⟳  Rescan ports").clicked() {
                            app.refresh_ports();
                            app.fill_missing_ports();
                        }
                        if ui.button("✨  Auto-detect").clicked() {
                            app.refresh_ports();
                            let before = app.settings.device.clone();
                            app.auto_detect();
                            if app.settings.device == before && app.device().is_none() {
                                app.toast("No known surface found. Is it plugged in?", RED);
                            }
                        }
                    });
                    if app.ports_in.is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new("No MIDI devices found.").color(RED));
                    }
                });

                cols[0].add_space(14.0);
                widgets::card(&mut cols[0], "Programming surface", |ui| prog_card(app, ui));

                // ---- Eos -------------------------------------------------------
                widgets::card(&mut cols[1], "Eos console", |ui| eos_card(app, ui));
            });

            ui.add_space(14.0);
            widgets::card(ui, "Startup and updates", |ui| {
                ui.checkbox(
                    &mut app.settings.autostart,
                    "Start the bridge automatically when the app opens",
                );
                let tray = app.has_tray();
                let mut background = !app.settings.quit_on_close;
                ui.add_enabled_ui(tray, |ui| {
                    ui.checkbox(
                        &mut background,
                        "Keep the bridge running in the background when the window is closed (open it again from the tray icon). When it's stopped, closing quits.",
                    )
                });
                app.settings.quit_on_close = !background;
                if !tray {
                    ui.label(
                        RichText::new("No tray icon on this system, so closing the window quits.")
                            .size(12.0)
                            .color(FAINT),
                    );
                }
                ui.add_space(8.0);
                update_settings(app, ui);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Settings and mappings are stored in {}",
                        crate::settings::config_dir().display()
                    ))
                    .size(12.0)
                    .color(FAINT),
                );
            });
        });
    if app.settings != before {
        app.save_settings();
    }
}

/// New-build notifications from the GitHub releases page.
fn update_settings(app: &mut App, ui: &mut Ui) {
    use crate::update::State;
    let mut check = !app.settings.no_update_check;
    ui.checkbox(
        &mut check,
        "Tell me when a new build is out (checks GitHub every few hours)",
    );
    app.settings.no_update_check = !check;
    let mut tests = !app.settings.stable_only;
    ui.add_enabled_ui(check, |ui| {
        ui.checkbox(&mut tests, "Include test builds (pre-releases)")
    });
    if tests == app.settings.stable_only {
        app.settings.stable_only = !tests;
        app.updates.reset();
    }
    ui.horizontal(|ui| {
        let state = app.updates.state();
        let busy = state == State::Checking;
        if ui
            .add_enabled(!busy, egui::Button::new("Check now"))
            .clicked()
        {
            app.settings.skip_update = None;
            app.check_updates(true);
        }
        let when = app.updates.checked_at.lock().unwrap().clone();
        let (text, col) = match &state {
            State::Checking => ("Checking…".to_string(), DIM),
            State::Available(r) => (format!("{} is out", r.version), GREEN),
            State::UpToDate => (
                format!("Up to date (v{})", env!("CARGO_PKG_VERSION")),
                FAINT,
            ),
            State::Failed(_) => ("Couldn't reach GitHub, will try again later".into(), ACCENT),
            State::Idle => (format!("v{}", env!("CARGO_PKG_VERSION")), FAINT),
        };
        let when = match (&state, when) {
            (State::Checking | State::Idle, _) | (_, None) => String::new(),
            (_, Some(t)) => format!("  ·  checked {t}"),
        };
        ui.label(RichText::new(format!("{text}{when}")).size(12.0).color(col));
        if let Some(v) = &app.settings.skip_update {
            ui.label(
                RichText::new(format!("(skipping {v})"))
                    .size(12.0)
                    .color(FAINT),
            );
        }
    });
}

/// A second surface (Fire, Launchpad) that stays on the programming keypad
/// beside the main surface.
fn prog_card(app: &mut App, ui: &mut Ui) {
    use crate::settings::{prog_capable, ProgSurface};
    ui.label(
        RichText::new(
            "Use an Akai Fire or Launchpad as a programming keypad beside the main surface. \
             It always shows the keypad, leaves faders to the main surface, and locks with it.",
        )
        .size(12.0)
        .color(FAINT),
    );
    ui.add_space(6.0);
    let current = app
        .settings
        .prog
        .as_ref()
        .and_then(|p| p.device())
        .map_or("None", |d| d.name);
    let mut chosen: Option<Option<&'static str>> = None;
    egui::ComboBox::from_id_salt("prog_device")
        .width(ui.available_width())
        .selected_text(current)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(app.settings.prog.is_none(), "None")
                .clicked()
            {
                chosen = Some(None);
            }
            for d in app.devices.iter().filter(|d| prog_capable(d)) {
                let sel = app.settings.prog.as_ref().is_some_and(|p| p.device == d.id);
                if ui.selectable_label(sel, d.name).clicked() {
                    chosen = Some(Some(d.id));
                }
            }
        });
    match chosen {
        Some(None) => app.settings.prog = None,
        Some(Some(id)) if app.settings.prog.as_ref().is_none_or(|p| p.device != id) => {
            let d = crate::devices::find(id).unwrap();
            // Pick its ports, avoiding the main surface's.
            let free = |ports: &[String], taken: &Option<String>| {
                let others: Vec<String> = ports
                    .iter()
                    .filter(|p| Some(*p) != taken.as_ref())
                    .cloned()
                    .collect();
                crate::midi::best_port(&others, &d)
            };
            app.settings.prog = Some(ProgSurface {
                device: id.to_string(),
                midi_in: free(&app.ports_in, &app.settings.midi_in),
                midi_out: free(&app.ports_out, &app.settings.midi_out),
                mapping: None,
            });
        }
        _ => {}
    }
    let (ports_in, ports_out) = (app.ports_in.clone(), app.ports_out.clone());
    let Some(p) = app.settings.prog.as_mut() else {
        return;
    };
    ui.add_space(8.0);
    port_combo(ui, "MIDI input", "prog_midi_in", &ports_in, &mut p.midi_in);
    port_combo(
        ui,
        "MIDI output",
        "prog_midi_out",
        &ports_out,
        &mut p.midi_out,
    );
    if p.midi_in.is_some() && p.midi_in == app.settings.midi_in {
        ui.label(RichText::new("That's the main surface's port. Pick the other one.").color(RED));
    }
    // Two pad surfaces: either can be the main one.
    let main_is_pads = app.device().is_some_and(|d| prog_capable(&d));
    ui.add_space(4.0);
    let swap = ui
        .add_enabled(
            main_is_pads,
            egui::Button::new("⇄  Make this the main surface"),
        )
        .on_hover_text("Swap: this surface runs the faders, the main one becomes the keypad")
        .on_disabled_hover_text("Only a pad surface (Fire, Launchpad) can be the keypad");
    if swap.clicked() {
        let p = app.settings.prog.take().unwrap();
        let s = &mut app.settings;
        app.settings.prog = Some(ProgSurface {
            device: s.device.clone().unwrap_or_default(),
            midi_in: s.midi_in.take(),
            midi_out: s.midi_out.take(),
            mapping: s.mapping.take(),
        });
        let s = &mut app.settings;
        s.device = Some(p.device);
        s.midi_in = p.midi_in;
        s.midi_out = p.midi_out;
        s.mapping = p.mapping;
        app.load_mapping();
    }
}

fn port_combo(ui: &mut Ui, label: &str, id: &str, ports: &[String], value: &mut Option<String>) {
    ui.label(RichText::new(label).color(DIM));
    let missing = value.as_ref().is_some_and(|v| !ports.contains(v));
    let text = match value {
        Some(v) if missing => format!("{v}  (not connected)"),
        Some(v) => v.clone(),
        None => "Choose...".into(),
    };
    let text = if missing {
        RichText::new(text).color(RED)
    } else {
        RichText::new(text)
    };
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .selected_text(text)
        .show_ui(ui, |ui| {
            for p in ports {
                if ui
                    .selectable_label(value.as_deref() == Some(p.as_str()), p)
                    .clicked()
                {
                    *value = Some(p.clone());
                }
            }
        });
    ui.add_space(4.0);
}

fn console_picker(app: &mut App, ui: &mut Ui) {
    if !app.scanned_once {
        app.scanned_once = true;
        crate::discover::start(app.scan.clone(), app.repaint.clone());
    }
    let scan = app.scan.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let host = app.settings.eos.host.trim().to_string();
    let found_match = scan
        .found
        .iter()
        .find(|c| c.ip.to_string() == host || (c.this_computer && host == "127.0.0.1"));
    let label = |c: &crate::discover::Console| {
        let who = if c.this_computer {
            "This computer".to_string()
        } else {
            c.ip.to_string()
        };
        match &c.version {
            Some(v) if !v.is_empty() => format!("{who}  ·  Eos {v}"),
            _ => who,
        }
    };
    let selected_text = if app.manual_ip {
        "Enter IP manually".to_string()
    } else if let Some(c) = found_match {
        label(c)
    } else if host.is_empty() {
        "Choose a console...".to_string()
    } else {
        format!("{host}  (not found on the network)")
    };

    ui.label(RichText::new("Console").color(DIM));
    ui.horizontal(|ui| {
        let mut pick: Option<Option<String>> = None;
        egui::ComboBox::from_id_salt("console_pick")
            .width(260.0)
            .selected_text(selected_text)
            .show_ui(ui, |ui| {
                for c in &scan.found {
                    let ip = if c.this_computer {
                        "127.0.0.1".to_string()
                    } else {
                        c.ip.to_string()
                    };
                    let sel = !app.manual_ip && (host == ip || c.ip.to_string() == host);
                    if ui.selectable_label(sel, label(c)).clicked() {
                        pick = Some(Some(ip));
                    }
                }
                if scan.found.is_empty() {
                    let msg = if scan.running {
                        "Searching..."
                    } else {
                        "No consoles found"
                    };
                    ui.add_enabled(false, egui::Button::selectable(false, msg));
                }
                ui.separator();
                if ui
                    .selectable_label(app.manual_ip, "Enter IP manually...")
                    .clicked()
                {
                    pick = Some(None);
                }
            });
        match pick {
            Some(Some(ip)) => {
                app.settings.eos.host = ip;
                app.manual_ip = false;
            }
            Some(None) => app.manual_ip = true,
            None => {}
        }
        if scan.running {
            ui.spinner();
            ui.label(
                RichText::new(format!("{}/{}", scan.done, scan.total))
                    .size(12.0)
                    .color(FAINT),
            );
        } else if ui
            .button("⟳  Scan")
            .on_hover_text("Search the network for Eos consoles")
            .clicked()
        {
            crate::discover::start(app.scan.clone(), app.repaint.clone());
        }
    });
    if app.manual_ip || (found_match.is_none() && !scan.running && !host.is_empty()) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("IP address").color(DIM));
            ui.add(
                egui::TextEdit::singleline(&mut app.settings.eos.host)
                    .desired_width(170.0)
                    .hint_text("e.g. 10.101.100.101"),
            );
        });
    }
    if !scan.running && !scan.networks.is_empty() {
        ui.label(
            RichText::new(format!(
                "Searched {} for Eos on TCP port {}.",
                scan.networks.join(", "),
                crate::discover::EOS_TCP_PORT
            ))
            .size(11.5)
            .color(FAINT),
        );
    }
    ui.add_space(8.0);
}

fn eos_card(app: &mut App, ui: &mut Ui) {
    console_picker(app, ui);
    let users = crate::engine::lock(&app.status).users.clone();
    let user_before = app.settings.eos.user;
    let mut new_user = None;
    let settings = &mut app.settings;
    let eos = &mut settings.eos;
    let names = &mut settings.user_names;
    ui.label(RichText::new("Connection").color(DIM));
    ui.horizontal(|ui| {
        for (t, name) in [
            (Transport::Tcp, "TCP (remote)"),
            (Transport::Udp, "UDP"),
            (Transport::TcpSlip, "TCP SLIP"),
        ] {
            if ui.selectable_label(eos.transport == t, name).clicked() && eos.transport != t {
                eos.transport = t;
                if t != Transport::Udp {
                    eos.tcp_port = t.default_port();
                }
            }
        }
    });
    ui.add_space(6.0);
    let tcp = eos.transport != Transport::Udp;
    egui::Grid::new("eos")
        .num_columns(2)
        .spacing([14.0, 10.0])
        .show(ui, |ui| {
            if tcp {
                ui.label(RichText::new("Eos TCP port").color(DIM));
                ui.add(egui::DragValue::new(&mut eos.tcp_port).range(1..=65535));
                ui.end_row();
            } else {
                ui.label(RichText::new("Send to port").color(DIM));
                ui.add(egui::DragValue::new(&mut eos.send_port).range(1..=65535));
                ui.end_row();
                ui.label(RichText::new("Listen on port").color(DIM));
                ui.add(egui::DragValue::new(&mut eos.listen_port).range(1..=65535));
                ui.end_row();
            }
            ui.label(RichText::new("Eos user").color(DIM));
            ui.horizontal(|ui| {
                let label = |u: &crate::eos::EosUser| {
                    u.title(names.get(&u.id.to_string()).map(String::as_str))
                };
                let current = users
                    .iter()
                    .find(|u| u.id == eos.user)
                    .map(label)
                    .unwrap_or_else(|| match (eos.user, names.get(&eos.user.to_string())) {
                        (0, _) => "User 0 · background".into(),
                        (n, Some(name)) if !name.trim().is_empty() => {
                            format!("User {n}: {}", name.trim())
                        }
                        (n, _) => format!("User {n}"),
                    });
                egui::ComboBox::from_id_salt("eos_user")
                    .selected_text(current)
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        if users.is_empty() {
                            ui.label(
                                RichText::new("Connect to Eos to list its users")
                                    .size(12.0)
                                    .color(FAINT),
                            );
                        }
                        for u in users.iter() {
                            ui.selectable_value(&mut eos.user, u.id, label(u));
                        }
                    });
                ui.add(egui::DragValue::new(&mut eos.user).range(0..=999))
                    .on_hover_text("Or type a user number");
            });
            ui.end_row();
            // Eos doesn't send user labels over OSC, so they're named here.
            if eos.user > 0 {
                ui.label(RichText::new("User name").color(DIM));
                ui.vertical(|ui| {
                    let key = eos.user.to_string();
                    let mut text = names.get(&key).cloned().unwrap_or_default();
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .hint_text("e.g. Scott M | LogicProductions")
                            .desired_width(240.0),
                    );
                    if resp.changed() {
                        if text.trim().is_empty() {
                            names.remove(&key);
                        } else {
                            names.insert(key, text);
                        }
                    }
                    ui.label(
                        RichText::new(format!(
                            "Shown for user {} in the app. Eos doesn't share user labels over OSC.",
                            eos.user
                        ))
                        .size(11.0)
                        .color(FAINT),
                    );
                });
                ui.end_row();
            }
        });
    if eos.user != user_before {
        new_user = Some(eos.user);
    }
    ui.add_space(10.0);

    let same_machine = matches!(eos.host.trim(), "127.0.0.1" | "localhost");
    let local = crate::settings::local_ip_toward(&eos.host);
    let rows: Vec<(&str, String)> = if tcp {
        vec![("Eos TCP port", eos.tcp_port.to_string())]
    } else {
        let tx_ip = if same_machine {
            "127.0.0.1".to_string()
        } else {
            local
                .map(|ip| ip.to_string())
                .unwrap_or_else(|| "this computer's IP".into())
        };
        vec![
            ("OSC RX port", eos.send_port.to_string()),
            ("OSC TX port", eos.listen_port.to_string()),
            ("OSC TX IP", tx_ip),
        ]
    };
    egui::Frame::new()
        .fill(TRACK)
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            let where_ = if tcp {
                "Nothing to set in Eos for port 3032"
            } else {
                "In Eos: Setup > System > Show Control > OSC"
            };
            ui.label(RichText::new(where_).size(12.5).color(DIM));
            egui::Grid::new("eos_side")
                .num_columns(2)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    for (k, v) in rows {
                        ui.label(RichText::new(k).color(FAINT));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&v).monospace().color(ACCENT));
                            if v.chars().any(|c| c.is_ascii_digit())
                                && ui.small_button("Copy").clicked()
                            {
                                ui.ctx().copy_text(v.clone());
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    ui.add_space(6.0);
    let hint = if tcp {
        "The bridge connects to Eos and Eos answers on the same connection, so nothing in Eos has to point at this computer. Best for running from a laptop or Linux box on the show network. Port 3032 works by default. For TCP SLIP (3037), turn on Third Party OSC under Setup > Device Settings > Network > Interface Protocols (in the Shell before Eos 3.3).".to_string()
    } else {
        match local {
            Some(ip) if !same_machine => format!(
                "Eos sends to {ip} (this computer). Allow UDP port {} in its firewall. To avoid setting the TX IP, use TCP.",
                eos.listen_port
            ),
            _ => "Use 127.0.0.1 when the bridge runs on the console or Nomad PC.".into(),
        }
    };
    ui.label(RichText::new(hint).size(12.0).color(FAINT));
    if let Some(u) = new_user {
        app.set_eos_user(u);
    }
}
