//! The desktop app (egui / eframe).

mod about;
mod live;
mod mapping_view;
mod setup;
pub mod theme;
mod tray;
mod widgets;
mod window_frame;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, RichText, Stroke};

use crate::devices::{self, DeviceInfo};
use crate::engine::{self, lock, BridgeConfig, BridgeHandle, Command, LogKind, Shared, Status};
use crate::mapping::Mapping;
use crate::midi;
use crate::settings::{self, MappingSource, Settings};
use theme::*;

/// The app logo (also used for the window, taskbar and dock icon).
pub const LOGO_PNG: &[u8] = include_bytes!("../../assets/icon-256.png");

fn logo_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(LOGO_PNG).expect("embedded logo is a valid PNG")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Live,
    Mapping,
    Setup,
    Log,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnTarget {
    Existing(usize),
    New,
    /// Recording the lock sequence: every press is added until Done.
    LockSequence,
}

pub struct App {
    pub settings: Settings,
    /// Settings the running bridge was started with.
    running_settings: Option<Settings>,
    status: Shared,
    /// The programming surface's status (pads, screen, lights).
    pub prog_status: Shared,
    /// The programming surface's mapping, while it runs.
    pub prog_mapping: Option<Mapping>,
    bridge: Option<BridgeHandle>,
    pub tab: Tab,
    pub devices: Vec<DeviceInfo>,
    pub ports_in: Vec<String>,
    pub ports_out: Vec<String>,
    pub mapping_src: MappingSource,
    pub mapping: Option<Mapping>,
    pub mapping_error: Option<String>,
    pub mapping_dirty: bool,
    pub selected: Option<usize>,
    pub learn: Option<LearnTarget>,
    learn_since: Instant,
    pub calibrating: bool,
    pub save_as_name: String,
    toast: Option<(String, Color32, Instant)>,
    pub repaint: engine::Repaint,
    /// Preview mode: animated fake data, no hardware or Eos needed.
    demo: Option<Instant>,
    /// Demo mode: virtual fader levels set by clicking pads.
    demo_pads: std::collections::HashMap<u32, f32>,
    pub logo: egui::TextureHandle,
    pub show_about: bool,
    tray: Option<tray::Tray>,
    /// Set by Quit: the next close really closes.
    quitting: bool,
    pub scan: crate::discover::SharedScan,
    pub scanned_once: bool,
    pub manual_ip: bool,
    pub updates: crate::update::Updates,
    /// Set by "Check now", so the result gets a toast either way.
    pub update_asked: bool,
    /// Toasted about this version already.
    update_told: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, demo: Option<String>) -> Self {
        apply(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let repaint: engine::Repaint = Arc::new(move || ctx.request_repaint());
        let mut app = Self {
            settings: Settings::load(),
            running_settings: None,
            status: Arc::new(Mutex::new(Status::default())),
            prog_status: Arc::new(Mutex::new(Status::default())),
            prog_mapping: None,
            bridge: None,
            tab: Tab::Live,
            devices: devices::registry(),
            ports_in: vec![],
            ports_out: vec![],
            mapping_src: MappingSource::BuiltIn("xtouch-compact"),
            mapping: None,
            mapping_error: None,
            mapping_dirty: false,
            selected: None,
            learn: None,
            learn_since: Instant::now(),
            calibrating: false,
            save_as_name: String::new(),
            toast: None,
            repaint,
            demo: None,
            demo_pads: Default::default(),
            logo: {
                let icon = logo_icon();
                let img = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                );
                cc.egui_ctx
                    .load_texture("logo", img, egui::TextureOptions::LINEAR)
            },
            show_about: false,
            tray: tray::create(cc.egui_ctx.clone(), &logo_icon()),
            quitting: false,
            scan: Default::default(),
            scanned_once: false,
            manual_ip: false,
            updates: Default::default(),
            update_asked: false,
            update_told: None,
        };
        if let Some(device) = demo {
            app.start_demo(&device);
            return app;
        }
        app.refresh_ports();
        if app.device().is_none() {
            app.auto_detect();
        }
        app.fill_missing_ports();
        app.load_mapping();
        if app.settings.autostart && app.ready().is_ok() {
            app.start();
        }
        if app.device().is_none() {
            app.tab = Tab::Setup;
        }
        app
    }

    pub fn device(&self) -> Option<DeviceInfo> {
        settings::device_from(&self.settings)
    }

    pub fn is_running(&self) -> bool {
        self.demo.is_some() || self.bridge.as_ref().is_some_and(|b| !b.is_finished())
    }

    /// Press and release a control from the screen (pad grid clicks).
    pub fn press_control(&mut self, control: &str) {
        use crate::devices::{ControlEvent, EventKind};
        if let Some(b) = &self.bridge {
            for kind in [EventKind::Press, EventKind::Release] {
                b.send(Command::Control(ControlEvent {
                    control: control.to_string(),
                    kind,
                }));
            }
            return;
        }
        // Demo: move the virtual fader the pad belongs to.
        let step = self
            .mapping
            .as_ref()
            .and_then(|m| m.bindings.iter().find(|b| b.control == control && !b.shift))
            .map(|b| b.action.clone());
        if let Some(crate::mapping::Action::Mode { mode, .. }) = &step {
            // Demo: clicking a mode button toggles it (holds can't be held with a click).
            let mut st = lock(&self.status);
            st.pad_mode = if st.pad_mode == *mode {
                String::new()
            } else {
                mode.clone()
            };
            return;
        }
        if !lock(&self.status).pad_mode.is_empty() {
            return;
        }
        if let Some(crate::mapping::Action::FaderStep { fader, step, steps }) = step {
            let (level, _) = crate::mapping::Action::step_levels(step, steps);
            if let Some(f) = lock(&self.status).faders.get_mut(fader as usize - 1) {
                f.level = level;
                f.touched = Some(Instant::now());
            }
            self.demo_pads.insert(fader, level);
        }
    }

    fn start_demo(&mut self, device: &str) {
        // `main+prog`, e.g. `xtouch-compact+akai-fire`: a programming surface too.
        let (device, prog) = device.split_once('+').unwrap_or((device, ""));
        // Only the surfaces named: not a programming surface from saved settings.
        self.settings.prog = None;
        if let Some(p) = crate::devices::find(prog) {
            let port = Some(format!("{} (demo)", p.name));
            let ps = crate::settings::ProgSurface {
                device: p.id.into(),
                midi_in: port.clone(),
                midi_out: port,
                mapping: None,
            };
            self.prog_mapping = ps.load_mapping().ok();
            self.settings.prog = Some(ps);
            lock(&self.prog_status).running = true;
        }
        let info = crate::devices::find(device)
            .or_else(|| crate::devices::find("xtouch-compact"))
            .expect("built-in device");
        self.settings.device = Some(info.id.into());
        self.settings.midi_in = Some(format!("{} (demo)", info.name));
        self.settings.midi_out = self.settings.midi_in.clone();
        self.load_mapping();
        self.demo = Some(Instant::now());
        let mut st = lock(&self.status);
        st.running = true;
        st.device_name = info.name.into();
        st.eos_target = "10.101.100.101:8082".into();
        st.faders = vec![Default::default(); 10];
        let names = [
            "Cue 1/1",
            "House",
            "Front Wash",
            "",
            "Movers Spot",
            "Sub 5",
            "Cyc RGB",
            "",
            "Haze",
            "Worklights",
        ];
        for (f, n) in st.faders.iter_mut().zip(names) {
            f.name = n.into();
        }
        st.page = 2;
        for (i, t) in [
            "Starting demo mode",
            "OSC: sending to 10.101.100.101:8082, listening on 8081",
            "Eos is talking to us",
            "Selection: 4 channel(s)",
            "Fader page 2",
            "Bump 3 on (was 40%)",
            "Bump 3 off, back to 40%",
            "Key go_0",
        ]
        .iter()
        .enumerate()
        {
            st.push_log(if i < 3 { LogKind::Info } else { LogKind::Event }, *t);
        }
    }

    fn tick_demo(&mut self, started: Instant) {
        let grid = self.device().and_then(|d| d.grid).unwrap_or((8, 8));
        let t = started.elapsed().as_secs_f32();
        let mut st = lock(&self.status);
        let now = Instant::now();
        st.eos_last_rx = Some(now);
        st.show_name = "A Midsummer Night's Dream".into();
        st.eos_user = self.settings.eos.user;
        st.cmd_line = "LIVE: Cue 12 : Chan 1 Thru 5 @ Full #  Chan 21 Thru 24 @ 50".into();
        if st.users.is_empty() {
            st.users = [
                (1, "ETCnomad", "Scotts-SmackBoo"),
                (2, "ETCnomad", "FOH-Laptop"),
                (3, "Ion Xe", "Stage-Left"),
            ]
            .map(|(id, kind, name)| crate::eos::EosUser {
                id,
                kind: kind.into(),
                name: name.into(),
            })
            .to_vec();
        }
        st.selected = 4;
        {
            // Status lights: Eos up, cue waiting (flashing), channels selected.
            use crate::devices::Light;
            let flash = ((t / 0.45) as u64).is_multiple_of(2);
            st.lights = vec![
                Light::Green,
                if flash {
                    Light::Green
                } else {
                    Light::DullGreen
                },
                Light::Green,
                if st.locked { Light::Red } else { Light::Off },
            ];
        }
        st.osc_tx = (t * 37.0) as u64;
        st.osc_rx = (t * 52.0) as u64;
        let levels = [0.85, 0.62, 1.0, 0.4, 0.0, 0.73, 0.55, 0.3, 0.92, 0.15];
        for (i, f) in st.faders.iter_mut().enumerate() {
            let wobble = ((t * 0.6 + i as f32 * 0.9).sin() * 0.05).max(-levels[i]);
            f.level = (levels[i] + if i == 1 || i == 6 { wobble } else { 0.0 }).clamp(0.0, 1.0);
            f.bumped = i == 2;
            f.waiting_pickup = i == 7;
            if i == 6 {
                f.touched = Some(now);
            }
        }
        let p = |x: f32| (x.sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        for (k, v) in [
            ("pan", 0.42 + 0.1 * (t * 0.5).sin()),
            ("tilt", 0.67),
            ("zoom", 0.35),
            ("color/hue", p(t * 0.2)),
            ("color/sat", 0.8),
            ("ctc", 0.55),
        ] {
            st.params.insert(k.into(), v);
        }
        if let Some(m) = &self.mapping {
            // Launchpad demo: pads show the virtual faders, buttons their colours.
            for (i, f) in st.faders.iter_mut().enumerate() {
                if let Some(l) = self.demo_pads.get(&(i as u32 + 1)) {
                    f.level = *l;
                }
            }
            let levels: Vec<f32> = st.faders.iter().map(|f| f.level).collect();
            for b in &m.bindings {
                if let (Some(c), false) = (
                    b.color,
                    matches!(b.action, crate::mapping::Action::FaderStep { .. }),
                ) {
                    st.surface.insert(b.control.clone(), c);
                }
                // GO flashes while a cue is waiting.
                if let (crate::mapping::Action::Key(k), Some(on)) = (&b.action, b.color_active) {
                    if k == "go_0" && ((t * 1000.0 / 450.0) as u32) & 1 == 1 {
                        st.surface.insert(b.control.clone(), on);
                    }
                }
            }
            for (i, l) in levels.iter().enumerate() {
                for (c, v) in crate::engine::strip_colours(m, i as u32 + 1, *l) {
                    st.surface.insert(c, v);
                }
            }
        }
        if let (Some(m), false) = (&self.mapping, st.pad_mode.is_empty()) {
            // Demo modes: a few palettes, or fader pages 1-6 and 9 with content.
            let mode = st.pad_mode.clone();
            let cp = [5, 9, 13, 16, 36, 45, 48, 53, 3, 3, 96, 17];
            for slot in 0..(grid.0 as u32 * grid.1 as u32).min(64) {
                let pad = crate::engine::modes::slot_pad(slot, grid);
                let colour = match mode.as_str() {
                    "keypad" => m
                        .keypad_binding(&pad, grid.1)
                        .and_then(|b| b.color)
                        .unwrap_or(0),
                    "pages" if slot + 1 == st.page as u32 => 3,
                    "pages" if slot < 6 || slot == 8 => 96,
                    "pages" => 0,
                    "cp" => cp.get(slot as usize).copied().unwrap_or(0),
                    "fp" if slot < 10 => 36,
                    "bp" if slot < 7 => 90,
                    _ => 0,
                };
                st.surface.insert(pad, colour);
            }
            for b in &m.bindings {
                if let crate::mapping::Action::Mode { mode: bm, .. } = &b.action {
                    if *bm == mode {
                        st.surface
                            .insert(b.control.clone(), b.color_active.unwrap_or(3));
                    }
                }
            }
        }
        if let (Some(m), true) = (&self.mapping, st.locked) {
            let cfg = &m.file.lock;
            st.surface_rgb =
                crate::engine::surface_lock::icon_frame_in(grid, &cfg.rgb_stops(), cfg.speed, t)
                    .into_iter()
                    .collect();
        }
        st.cue_active = crate::eos::parse_cue_text("1/12 Act 1 Sunrise 5.0 100%");
        st.cue_pending = crate::eos::parse_cue_text("1/13 Storm builds 8.0");
        st.cue_progress = Some(((t * 0.15) % 1.2).min(1.0));
        for (k, v) in [
            ("pan", format!("{:.1}", -40.0 + 30.0 * (t * 0.5).sin())),
            ("tilt", "62.0".into()),
            ("zoom", "24".into()),
            ("color/hue", format!("{:.0}", p(t * 0.2) * 360.0)),
            ("color/sat", "80".into()),
            ("ctc", "3200".into()),
        ] {
            st.param_text.insert(k.into(), v);
        }
        if self.device().is_some_and(|d| d.id == "akai-fire") {
            // The Fire's OLED: page, cue and selection; knob 2 touched now and then.
            let knob = ((t as u32) % 8 >= 6).then(|| {
                let pan = st.param_text.get("pan").cloned().unwrap_or_default();
                ("Pan".to_string(), pan)
            });
            let view = crate::screen::View {
                page: st.page,
                selected: st.selected,
                eos_online: true,
                locked: st.locked,
                show: st.show_name.clone(),
                scroll: (t * 1000.0 / 60.0) as u32 * 2,
                cmd: (st.pad_mode == "keypad").then(|| st.cmd_line.clone()),
                cue: st.cue_active.clone(),
                next: st.cue_pending.clone(),
                progress: st.cue_progress,
                mode: if st.pad_mode.is_empty() {
                    String::new()
                } else {
                    crate::mapping::mode_name(&st.pad_mode).to_string()
                },
                knob,
            };
            st.screen = crate::screen::render(&view);
        }
        if st.activity.is_empty() || ((t * 10.0) as u32).is_multiple_of(25) {
            let device = self.settings.device.clone().unwrap_or_default();
            let controls = if device == "akai-fire" {
                [
                    "pad.3.3",
                    "button.play",
                    "knob.2",
                    "pad.1.5",
                    "button.step",
                    "knob.select",
                ]
            } else if device.starts_with("launchpad") {
                [
                    "pad.4.3",
                    "button.top.1",
                    "pad.6.7",
                    "button.side.3",
                    "pad.1.5",
                    "button.top.4",
                ]
            } else {
                [
                    "fader.7",
                    "encoder.right.1",
                    "button.fader.3",
                    "note.54",
                    "encoder.top.3",
                    "note.50",
                ]
            };
            let c = controls[(t as usize / 2) % controls.len()];
            st.activity.insert(c.into(), now);
            let kind = if c.starts_with("fader") {
                crate::devices::EventKind::Absolute(0.55)
            } else if c.starts_with("encoder") {
                crate::devices::EventKind::Encoder(65)
            } else {
                crate::devices::EventKind::Press
            };
            st.last_control = Some((
                crate::devices::ControlEvent {
                    control: c.into(),
                    kind,
                },
                now,
            ));
        }
        for c in ["fader.2", "note.53", "encoder.right.2", "note.13"] {
            st.activity
                .entry(c.into())
                .or_insert(now - Duration::from_secs(5));
        }
        // Demo programming surface: the keypad, with the main surface's Eos state.
        let prog = self.settings.prog.as_ref().and_then(|p| p.device());
        if let (Some(info), Some(m)) = (prog, &self.prog_mapping) {
            let g = info.grid.unwrap_or((8, 8));
            let mut p = lock(&self.prog_status);
            p.running = true;
            p.eos_last_rx = Some(now);
            p.pad_mode = "keypad".into();
            p.locked = st.locked;
            p.cmd_line = st.cmd_line.clone();
            p.selected = st.selected;
            if ((t * 10.0) as u32).is_multiple_of(30) || p.activity.is_empty() {
                let c = ["pad.3.2", "pad.2.5", "button.play", "pad.4.9"][(t as usize / 3) % 4];
                p.activity.insert(c.into(), now);
                p.last_control = Some((
                    crate::devices::ControlEvent {
                        control: c.into(),
                        kind: crate::devices::EventKind::Press,
                    },
                    now,
                ));
            }
            p.lights = st.lights.clone();
            p.surface.clear();
            for b in &m.bindings {
                if let (Some(c), false) = (b.color, b.control.starts_with("pad.")) {
                    p.surface.insert(b.control.clone(), c);
                }
            }
            // Keypad lights on the mode buttons, as the engine shows them.
            let k = &m.file.keypad;
            if !k.chord.is_empty() {
                for b in &m.bindings {
                    if matches!(b.action, crate::mapping::Action::Mode { .. }) {
                        let v = if k.chord.contains(&b.control) {
                            k.color_value()
                        } else if k.keep_modes {
                            continue;
                        } else {
                            0
                        };
                        p.surface.insert(b.control.clone(), v);
                    }
                }
            }
            for slot in 0..(g.0 as u32 * g.1 as u32).min(64) {
                let pad = crate::engine::modes::slot_pad(slot, g);
                let c = m
                    .keypad_binding(&pad, g.1)
                    .and_then(|b| b.color)
                    .unwrap_or(0);
                p.surface.insert(pad, c);
            }
            p.surface_rgb = if st.locked {
                let cfg = &m.file.lock;
                crate::engine::surface_lock::icon_frame_in(g, &cfg.rgb_stops(), cfg.speed, t)
                    .into_iter()
                    .collect()
            } else {
                Default::default()
            };
            if info.id == "akai-fire" {
                p.screen = crate::screen::render(&crate::screen::View {
                    page: st.page,
                    selected: st.selected,
                    eos_online: true,
                    locked: st.locked,
                    show: st.show_name.clone(),
                    scroll: (t * 1000.0 / 60.0) as u32 * 2,
                    cmd: Some(st.cmd_line.clone()),
                    cue: st.cue_active.clone(),
                    next: st.cue_pending.clone(),
                    progress: st.cue_progress,
                    mode: crate::mapping::mode_name("keypad").to_string(),
                    knob: None,
                });
            }
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, color: Color32) {
        self.toast = Some((text.into(), color, Instant::now()));
    }

    pub fn refresh_ports(&mut self) {
        self.ports_in = midi::input_names();
        self.ports_out = midi::output_names();
    }

    pub fn auto_detect(&mut self) {
        if let Some(i) = midi::detect(&self.ports_in, &self.devices) {
            let d = &self.devices[i];
            self.settings.device = Some(d.id.to_string());
            self.settings.midi_in = midi::best_port(&self.ports_in, d);
            self.settings.midi_out = midi::best_port(&self.ports_out, d);
            let name = d.name;
            self.toast(format!("Found {name}"), GREEN);
            self.load_mapping();
            self.save_settings();
        }
    }

    pub fn fill_missing_ports(&mut self) {
        let Some(d) = self.device() else { return };
        let missing =
            |p: &Option<String>, list: &[String]| p.as_ref().is_none_or(|p| !list.contains(p));
        if missing(&self.settings.midi_in, &self.ports_in) {
            if let Some(p) = midi::best_port(&self.ports_in, &d) {
                self.settings.midi_in = Some(p);
            }
        }
        if missing(&self.settings.midi_out, &self.ports_out) {
            if let Some(p) = midi::best_port(&self.ports_out, &d) {
                self.settings.midi_out = Some(p);
            }
        }
    }

    pub fn save_settings(&mut self) {
        if self.demo.is_some() {
            return; // never overwrite real settings with demo values
        }
        if let Err(e) = self.settings.save() {
            self.toast(format!("Couldn't save settings: {e}"), RED);
        }
    }

    /// Load the mapping named in settings (or the device default).
    pub fn load_mapping(&mut self) {
        self.selected = None;
        self.mapping_dirty = false;
        let Some(d) = self.device() else {
            self.mapping = None;
            return;
        };
        self.mapping_src = settings::resolve_source(&self.settings, &d);
        match settings::load_mapping(&self.mapping_src, &d) {
            Ok(m) => {
                self.mapping = Some(m);
                self.mapping_error = None;
                self.push_mapping_live();
            }
            Err(e) => {
                self.mapping = None;
                self.mapping_error = Some(format!("{e:#}"));
            }
        }
    }

    /// Send the in-memory mapping to the running bridge.
    pub fn push_mapping_live(&mut self) {
        if let (Some(b), Some(m)) = (&self.bridge, &self.mapping) {
            b.send(Command::ReloadMapping(m.clone()));
        }
    }

    /// Why the bridge can't start yet, if it can't.
    pub fn ready(&self) -> Result<(), String> {
        if self.device().is_none() {
            return Err("Choose your hardware in Setup".into());
        }
        match &self.settings.midi_in {
            Some(p) if self.ports_in.contains(p) => {}
            _ => return Err("Choose the MIDI input in Setup (is the surface plugged in?)".into()),
        }
        match &self.settings.midi_out {
            Some(p) if self.ports_out.contains(p) => {}
            _ => return Err("Choose the MIDI output in Setup".into()),
        }
        if self.mapping.is_none() {
            return Err("Fix the mapping errors first".into());
        }
        Ok(())
    }

    pub fn start(&mut self) {
        self.refresh_ports();
        if let Err(e) = self.ready() {
            self.toast(e, RED);
            return;
        }
        self.stop();
        let device = self.device().unwrap();
        let cfg = BridgeConfig {
            device: device.id,
            midi_in: self.settings.midi_in.clone().unwrap(),
            midi_out: self.settings.midi_out.clone().unwrap(),
            eos: self.settings.eos.clone(),
            mapping: self.mapping.clone().unwrap(),
            prog: self.prog_config(),
        };
        {
            let mut st = lock(&self.status);
            st.learn = false;
            st.quit_requested = false;
        }
        self.learn = None;
        self.bridge = Some(engine::start(
            cfg,
            self.status.clone(),
            self.repaint.clone(),
        ));
        self.running_settings = Some(self.settings.clone());
        self.save_settings();
    }

    /// The programming surface to start beside the main one, if it's set up
    /// and plugged in. Problems go to the log; the main surface starts anyway.
    fn prog_config(&mut self) -> Option<engine::ProgConfig> {
        let p = self.settings.prog.clone()?;
        let info = p.device()?;
        let warn = |app: &mut App, why: String| {
            lock(&app.status).push_log(engine::LogKind::Warn, why);
            None
        };
        let (Some(midi_in), Some(midi_out)) = (p.midi_in.clone(), p.midi_out.clone()) else {
            return warn(
                self,
                format!(
                    "Programming surface {}: choose its MIDI ports in Setup",
                    info.name
                ),
            );
        };
        if self.settings.midi_in.as_deref() == Some(midi_in.as_str()) {
            return warn(
                self,
                "The programming surface uses the main surface's MIDI port".into(),
            );
        }
        let mapping = match p.load_mapping() {
            Ok(m) => m,
            Err(e) => return warn(self, format!("Programming surface mapping: {e:#}")),
        };
        self.prog_mapping = Some(mapping.clone());
        Some(engine::ProgConfig {
            device: info.id,
            midi_in,
            midi_out,
            mapping,
            status: self.prog_status.clone(),
        })
    }

    /// Whether a programming surface is running beside the main one.
    pub fn prog_running(&self) -> bool {
        let st = lock(&self.prog_status);
        self.settings.prog.is_some() && st.running && !st.surface_lost
    }

    /// Press and release a control on the programming surface from the screen.
    pub fn press_prog_control(&mut self, control: &str) {
        use crate::devices::{ControlEvent, EventKind};
        if let Some(b) = &self.bridge {
            for kind in [EventKind::Press, EventKind::Release] {
                b.send(Command::ProgControl(ControlEvent {
                    control: control.to_string(),
                    kind,
                }));
            }
        }
    }

    pub fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    fn show_window(ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    pub fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn stop(&mut self) {
        if self.demo.take().is_some() {
            lock(&self.status).running = false;
        }
        if let Some(mut b) = self.bridge.take() {
            b.stop();
        }
        lock(&self.prog_status).running = false;
        self.running_settings = None;
    }

    /// Settings changed since start that only take effect after a restart.
    /// A newer build on GitHub that the user hasn't skipped.
    pub fn update_available(&self) -> Option<crate::update::Release> {
        match self.updates.state() {
            crate::update::State::Available(r)
                if !self.settings.no_update_check
                    && self.settings.skip_update.as_deref() != Some(r.version.as_str()) =>
            {
                Some(r)
            }
            _ => None,
        }
    }

    /// Looks for a new build: on start, every few hours, or now with `force`.
    pub fn check_updates(&mut self, force: bool) {
        if self.demo.is_some() || (self.settings.no_update_check && !force) {
            return;
        }
        let repaint = self.repaint.clone();
        self.updates
            .tick(!self.settings.stable_only, force, move || repaint());
        self.update_asked |= force;
    }

    fn poll_updates(&mut self) {
        use crate::update::State;
        self.check_updates(false);
        let state = self.updates.state();
        if state == State::Checking {
            return;
        }
        if let Some(r) = self.update_available() {
            if self.update_told.as_deref() != Some(r.version.as_str()) {
                self.update_told = Some(r.version.clone());
                self.update_asked = false;
                self.toast(
                    format!(
                        "Eos Bridge {} is out: click the green pill at the top",
                        r.version
                    ),
                    GREEN,
                );
            }
        } else if std::mem::take(&mut self.update_asked) {
            match state {
                State::Failed(e) => self.toast(format!("Couldn't check for updates: {e}"), RED),
                _ => self.toast("You're on the newest build", GREEN),
            }
        }
    }

    /// Green pill in the top bar while a new build is out; click for details.
    fn update_pill(&mut self, ui: &mut egui::Ui, compact: bool) {
        let Some(r) = self.update_available() else {
            return;
        };
        let text = if compact {
            format!("⬆ {}", r.version)
        } else {
            format!("⬆ Update {}", r.version)
        };
        let resp = widgets::pill(ui, GREEN, &text, "", true)
            .interact(egui::Sense::click())
            .on_hover_text(format!(
                "Eos Bridge {} is out{} (you have {}). Click for details.",
                r.version,
                if r.prerelease { " as a test build" } else { "" },
                env!("CARGO_PKG_VERSION")
            ));
        let mut skip = false;
        egui::Popup::menu(&resp)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_max_width(360.0);
                ui.label(
                    RichText::new(format!("Eos Bridge {} is out", r.version))
                        .size(15.0)
                        .strong()
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(format!(
                        "You have {}.{}",
                        env!("CARGO_PKG_VERSION"),
                        if r.prerelease {
                            " This one is a test build."
                        } else {
                            ""
                        }
                    ))
                    .size(12.0)
                    .color(DIM),
                );
                if !r.notes.is_empty() {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(160.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new(&r.notes).size(12.0).color(DIM));
                        });
                }
                ui.add_space(6.0);
                if let Some(url) = &r.download {
                    if ui.button("⬇  Download installer").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
                if ui.button("Open release page").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&r.url));
                }
                if ui.button("Skip this version").clicked() {
                    skip = true;
                    ui.close();
                }
            });
        if skip {
            self.settings.skip_update = Some(r.version);
            self.save_settings();
        }
    }

    pub fn needs_restart(&self) -> bool {
        match &self.running_settings {
            Some(r) if self.is_running() => {
                r.eos != self.settings.eos
                    || r.device != self.settings.device
                    || r.midi_in != self.settings.midi_in
                    || r.midi_out != self.settings.midi_out
                    || r.prog != self.settings.prog
            }
            _ => false,
        }
    }

    pub fn begin_learn(&mut self, target: LearnTarget) {
        if !self.is_running() {
            self.toast(
                "Start the bridge first so the app can hear your surface",
                ACCENT,
            );
            return;
        }
        self.learn = Some(target);
        self.learn_since = Instant::now();
        lock(&self.status).learn = true;
    }

    pub fn start_calibration(&mut self) {
        if !self.is_running() {
            self.toast(
                "Start the bridge first so the app can hear your faders",
                ACCENT,
            );
            return;
        }
        self.cancel_learn();
        self.calibrating = true;
        let mut st = lock(&self.status);
        st.raw_seen.clear();
        st.learn = true; // don't send calibration moves to Eos
    }

    pub fn finish_calibration(&mut self) {
        self.calibrating = false;
        let seen = {
            let mut st = lock(&self.status);
            st.learn = false;
            std::mem::take(&mut st.raw_seen)
        };
        let Some(m) = self.mapping.as_mut() else {
            return;
        };
        let motor_faders: Vec<String> = m
            .bindings
            .iter()
            .filter(|b| matches!(b.action, crate::mapping::Action::Fader(_)))
            .map(|b| b.control.clone())
            .collect();
        let mut done = vec![];
        for (control, (lo, hi)) in seen {
            if motor_faders.contains(&control) && hi.saturating_sub(lo) >= 40 {
                if lo <= 1 && hi >= 126 {
                    m.file.travel.remove(&control); // full range: no correction needed
                } else {
                    m.file.travel.insert(control.clone(), [lo, hi]);
                }
                done.push(format!("{control} {lo}-{hi}"));
            }
        }
        if done.is_empty() {
            self.toast(
                "Didn't see a full fader move. Try again, moving each fader end to end.",
                RED,
            );
            return;
        }
        done.sort();
        self.mapping_dirty = true;
        self.push_mapping_live();
        self.toast(
            format!(
                "Calibrated {}. Save the mapping to keep it.",
                done.join(", ")
            ),
            GREEN,
        );
    }

    /// Act as another Eos user; a running bridge switches straight away.
    pub fn set_eos_user(&mut self, user: u32) {
        if let Some(b) = &self.bridge {
            b.send(Command::SetUser(user));
        } else if self.demo.is_some() {
            lock(&self.status).eos_user = user;
        }
    }

    /// Lock or unlock the surface from the app.
    pub fn set_lock(&mut self, on: bool) {
        if let Some(b) = &self.bridge {
            b.send(Command::SetLock(on));
        } else if self.demo.is_some() {
            let mut st = lock(&self.status);
            st.locked = on;
            if !on {
                st.surface_rgb.clear();
            }
        }
    }

    pub fn cancel_learn(&mut self) {
        self.learn = None;
        lock(&self.status).learn = false;
    }

    fn poll_learn(&mut self, st: &Status) {
        let Some(target) = self.learn else { return };
        let Some((ev, at)) = &st.last_control else {
            return;
        };
        if *at <= self.learn_since {
            return;
        }
        if target == LearnTarget::LockSequence {
            self.learn_since = *at;
            if ev.kind == crate::devices::EventKind::Press {
                if let Some(m) = self.mapping.as_mut() {
                    m.file.lock.sequence.push(ev.control.clone());
                    self.mapping_dirty = true;
                }
                self.push_mapping_live();
            }
            return;
        }
        let ev = ev.clone();
        self.cancel_learn();
        mapping_view::apply_learned(self, target, ev);
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, st: &Status) {
        // The bar doubles as the window's title bar: drag to move, double-click to maximise.
        window_frame::drag_area(ui);
        // Narrow windows drop the pills' detail text, then the selection pill.
        // An update pill takes room too.
        let extra = if self.update_available().is_some() {
            300.0
        } else {
            0.0
        } + if self.settings.prog.is_some() {
            220.0
        } else {
            0.0
        };
        let width = ui.available_width() - extra;
        let (compact, tight) = (width < 1650.0, width < 1080.0);
        ui.horizontal(|ui| {
            ui.add_space(window_frame::LEFT_INSET);
            // Logo
            let logo = ui.add(
                egui::Image::new(&self.logo)
                    .fit_to_exact_size(egui::vec2(32.0, 32.0))
                    .sense(egui::Sense::click()),
            );
            if logo.on_hover_text("About Eos Bridge").clicked() {
                self.show_about = true;
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("EOS BRIDGE").size(17.0).strong().color(TEXT));
                ui.label(RichText::new("by LogicFlame").size(10.5).color(DIM));
            });
            ui.add_space(18.0);

            let running = self.is_running();
            let (eos_col, eos_txt) = if !running {
                (FAINT, "Eos")
            } else if st.eos_online() {
                (GREEN, "Eos online")
            } else {
                (RED, "Eos offline")
            };
            let target = if st.eos_target.is_empty() {
                format!("{}:{}", self.settings.eos.host, self.settings.eos.send_port)
            } else {
                st.eos_target.clone()
            };
            let target = if compact { String::new() } else { target };
            widgets::pill(ui, eos_col, eos_txt, &target, running && st.eos_online());

            // Narrow windows, and two surfaces, drop the maker's name.
            let short = |n: &'static str| {
                ["Novation ", "Behringer ", "Akai "]
                    .iter()
                    .find_map(|m| n.strip_prefix(m))
                    .unwrap_or(n)
            };
            let dev = self.device().map(|d| d.name).unwrap_or("No surface");
            let prog = self.settings.prog.as_ref().and_then(|p| p.device());
            let prog_up = self.prog_running();
            let (sc, stxt) = if running && st.running {
                match (&prog, prog_up) {
                    _ if st.surface_lost => (ACCENT, "Unplugged, waiting"),
                    (Some(_), false) => (ACCENT, "Keypad not connected"),
                    _ => (GREEN, "Connected"),
                }
            } else if st.error.is_some() {
                (RED, "Error")
            } else {
                (FAINT, "Idle")
            };
            let label = match &prog {
                Some(p) => format!("{} + {}", short(dev), short(p.name)),
                None if compact => short(dev).to_string(),
                None => dev.to_string(),
            };
            let tip = match &prog {
                Some(p) => format!(
                    "Main surface: {dev}{}\nProgramming keypad: {} ({})",
                    if st.surface_lost { " (unplugged, waiting for it)" } else { "" },
                    p.name,
                    if prog_up { "connected" } else if running { "not connected: it joins once plugged in" } else { "idle" }
                ),
                None if st.surface_lost => format!("Surface: {dev}\nUnplugged: the bridge carries on once it's back"),
                None => format!("Surface: {dev}"),
            };
            widgets::pill(ui, sc, &label, if compact || prog.is_some() { "" } else { stxt }, false)
                .on_hover_text(tip);

            if running {
                widgets::pill(ui, ACCENT, &format!("Page {}", st.page), "", false);
                let sel = if st.selected > 0 { BLUE } else { FAINT };
                if !tight {
                    let sel_text = if compact {
                        format!("{} sel", st.selected)
                    } else {
                        format!("{} selected", st.selected)
                    };
                    widgets::pill(ui, sel, &sel_text, "", false);
                }
                // The Eos user the bridge acts as; click to switch.
                if !tight {
                    let user = st.users.iter().find(|u| u.id == st.eos_user);
                    let names = &self.settings;
                    let text = user.map_or_else(
                        || match names.user_name(st.eos_user) {
                            Some(n) => format!("User {}: {n}", st.eos_user),
                            None => format!("User {}", st.eos_user),
                        },
                        |u| u.title(names.user_name(u.id)),
                    );
                    let resp = widgets::marquee_pill(ui, PURPLE, &text, if compact { 90.0 } else { 170.0 })
                        .interact(egui::Sense::click())
                        .on_hover_text(format!("{text}\nThe Eos user the bridge acts as (selection and command line follow it). Click to switch."));
                    let mut pick = None;
                    egui::Popup::menu(&resp).show(|ui| {
                        if st.users.is_empty() {
                            ui.label(RichText::new("No users listed by Eos yet").size(12.0).color(FAINT));
                        }
                        for u in &st.users {
                            if ui.selectable_label(u.id == st.eos_user, u.title(names.user_name(u.id))).clicked() {
                                pick = Some(u.id);
                            }
                        }
                    });
                    if let Some(id) = pick {
                        self.settings.eos.user = id;
                        self.set_eos_user(id);
                    }
                }
                let (lc, ltxt, ldetail) = match (st.locked, compact) {
                    (true, false) => (RED, "🔒 Locked", ""),
                    (true, true) => (RED, "🔒", ""),
                    (false, false) => (FAINT, "🔓 Unlocked", ""),
                    (false, true) => (FAINT, "🔓", ""),
                };
                let lock_pill = widgets::pill(ui, lc, ltxt, ldetail, st.locked)
                    .interact(egui::Sense::click())
                    .on_hover_text("Lock the surface: faders, pads and buttons do nothing until unlocked. Set the button sequence in Mapping.");
                if lock_pill.clicked() {
                    self.set_lock(!st.locked);
                }
            }
            self.update_pill(ui, compact);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close_tip = if self.tray.is_some() && !self.settings.quit_on_close && running {
                    "Close (the bridge keeps running in the tray)"
                } else {
                    "Quit"
                };
                window_frame::buttons(ui, close_tip);
                ui.add_space(6.0);
                if running {
                    if widgets::big_button(ui, "■  STOP", RED).clicked() {
                        self.stop();
                    }
                } else if widgets::big_button(ui, "▶  START", GREEN).clicked() {
                    self.start();
                }
                if self.needs_restart() && widgets::big_button(ui, "⟳  RESTART", ACCENT).clicked()
                {
                    self.start();
                }
            });
        });
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        let items = [
            (Tab::Live, "◉", "Live"),
            (Tab::Mapping, "⊞", "Mapping"),
            (Tab::Setup, "⚙", "Setup"),
            (Tab::Log, "☰", "Log"),
        ];
        for (tab, icon, name) in items {
            let selected = self.tab == tab;
            let (rect, resp) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
            let p = ui.painter();
            if selected {
                p.rect_filled(rect, CornerRadius::same(10), CARD_HI);
                p.rect_filled(
                    egui::Rect::from_min_size(
                        rect.left_top() + egui::vec2(0.0, 9.0),
                        egui::vec2(3.0, 22.0),
                    ),
                    CornerRadius::same(2),
                    ACCENT,
                );
            } else if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(10), CARD);
            }
            let col = if selected { TEXT } else { DIM };
            p.text(
                rect.left_center() + egui::vec2(18.0, 0.0),
                egui::Align2::LEFT_CENTER,
                icon,
                egui::FontId::proportional(16.0),
                if selected { ACCENT } else { col },
            );
            p.text(
                rect.left_center() + egui::vec2(44.0, 0.0),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(15.0),
                col,
            );
            if resp.clicked() {
                self.tab = tab;
            }
            ui.add_space(4.0);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(12.0);
            let (rect, resp) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(10), CARD);
            }
            p.text(
                rect.left_center() + egui::vec2(18.0, 0.0),
                egui::Align2::LEFT_CENTER,
                "ⓘ",
                egui::FontId::proportional(16.0),
                DIM,
            );
            p.text(
                rect.left_center() + egui::vec2(44.0, 0.0),
                egui::Align2::LEFT_CENTER,
                "About",
                egui::FontId::proportional(15.0),
                DIM,
            );
            if resp.clicked() {
                self.show_about = true;
            }
        });
    }

    fn footer(&self, ui: &mut egui::Ui, st: &Status) {
        ui.horizontal(|ui| {
            let small = |t: String| RichText::new(t).size(11.5).color(FAINT);
            ui.label(small(format!("OSC out {}  ·  in {}", st.osc_tx, st.osc_rx)));
            ui.label(small(format!("Mapping: {}", self.mapping_src.label())));
            if let Some(p) = &self.settings.prog {
                let name = p.device().map_or("Keypad", |d| d.name);
                let src = match &p.mapping {
                    Some(f) => f
                        .file_stem()
                        .map_or("file".into(), |s| s.to_string_lossy().to_string()),
                    None => "Built-in default".into(),
                };
                ui.label(small(format!("{name}: {src}")));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(small(format!("v{}", env!("CARGO_PKG_VERSION"))));
            });
        });
    }

    fn log_view(&self, ui: &mut egui::Ui, st: &Status) {
        widgets::screen_title(ui, "Log", "Everything the bridge has done this session.");
        widgets::card(ui, "", |ui| {
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for l in &st.log {
                        let col = match l.kind {
                            LogKind::Info => TEXT,
                            LogKind::Event => DIM,
                            LogKind::Warn => ACCENT,
                            LogKind::Error => RED,
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&l.time).monospace().color(FAINT));
                            ui.label(RichText::new(&l.text).monospace().color(col));
                        });
                    }
                });
        });
    }
}

impl eframe::App for App {
    /// Runs even while the window is hidden: tray clicks, quitting, closing.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Some(action) = self.tray.as_ref().and_then(|t| t.poll()) {
            match action {
                tray::TrayAction::Show => Self::show_window(ctx),
                tray::TrayAction::StartStop => {
                    if self.is_running() {
                        self.stop();
                    } else {
                        self.start();
                    }
                }
                tray::TrayAction::Lock => {
                    let locked = lock(&self.status).locked;
                    self.set_lock(!locked);
                }
                tray::TrayAction::Quit => self.quit(ctx),
            }
        }
        self.poll_updates();
        if lock(&self.status).quit_requested {
            self.quit(ctx);
        }
        // Closing the window while the bridge runs hides it; the bridge keeps
        // going behind the tray icon. Stopped, close just quits.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && self.tray.is_some()
            && !self.settings.quit_on_close
            && self.is_running()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        // While hidden, keep checking for tray clicks now and then.
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(started) = self.demo {
            self.tick_demo(started);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        let st = lock(&self.status).clone();
        if self.bridge.is_some() && self.bridge.as_ref().is_some_and(|b| b.is_finished()) {
            // Bridge stopped on its own (error or MIDI unplugged).
            self.bridge = None;
            self.running_settings = None;
            if let Some(e) = &st.error {
                let e = e.clone();
                self.toast(e, RED);
            }
        }
        self.poll_learn(&st);
        if self.learn.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cancel_learn();
        }
        // Keep "Eos online" fresh even when nothing else changes.
        ui.ctx().request_repaint_after(Duration::from_millis(500));

        egui::Panel::top("top")
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .show_separator_line(false)
            .show(ui, |ui| self.top_bar(ui, &st));
        egui::Panel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 6)),
            )
            .show_separator_line(false)
            .show(ui, |ui| self.footer(ui, &st));
        egui::Panel::left("nav")
            .exact_size(170.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show_separator_line(false)
            .show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ui, |ui| match self.tab {
                Tab::Live => live::show(self, ui, &st),
                Tab::Mapping => mapping_view::show(self, ui, &st),
                Tab::Setup => setup::show(self, ui),
                Tab::Log => self.log_view(ui, &st),
            });

        if self.show_about {
            about::show(self, ui.ctx());
        }
        window_frame::resize_edges(ui.ctx());

        // Toast
        if let Some((text, col, at)) = self.toast.clone() {
            let age = at.elapsed().as_secs_f32();
            if age > 4.0 {
                self.toast = None;
            } else {
                let alpha = (4.0 - age).min(1.0);
                egui::Area::new(egui::Id::unique("toast"))
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(CARD_HI.gamma_multiply(alpha))
                            .stroke(Stroke::new(1.0, col.gamma_multiply(alpha)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.label(RichText::new(text).color(TEXT.gamma_multiply(alpha)))
                            });
                    });
                ui.ctx().request_repaint();
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // Runs the safe-shutdown sequence (motors to zero) before the window closes.
        self.stop();
    }
}

pub fn run(demo: Option<String>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Eos Bridge")
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([980.0, 640.0])
            .with_icon(Arc::new(logo_icon()))
            .with_decorations(window_frame::NATIVE_FRAME)
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            // Linux: Wayland takes the icon from the .desktop file with this name (see desktop_entry.rs).
            .with_app_id("eos-bridge"), // must match desktop_entry::APP_ID
        ..Default::default()
    };
    eframe::run_native(
        "Eos Bridge",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, demo)))),
    )
}
