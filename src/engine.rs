//! The bridge engine: routes surface events to Eos and Eos state back to the surface.
//!
//! [`Core`] holds all behaviour (pickup, motor sync, bumps, paging, encoders)
//! as plain synchronous code that queues outgoing OSC and MIDI, so it can be
//! unit-tested without hardware. [`start`] runs it on a background thread
//! with real MIDI ports and a UDP socket, and publishes a [`Status`] for the UI.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Result;
use rosc::OscMessage;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

#[path = "engine_modes.rs"]
pub mod modes;
#[path = "engine_lights.rs"]
pub mod status_lights;
#[path = "engine_screen.rs"]
pub mod status_screen;
#[path = "engine_lock.rs"]
pub mod surface_lock;

use crate::devices::{palette, ControlEvent, Device, DeviceInfo, EventKind, Feedback};
use crate::eos::{self, cmd, EosClient, EosEvent};
use crate::mapping::{Action, Condition, EosConfig, Mapping};
use crate::midi;

/// An encoder wheel Eos lists: (name, value as shown, value, selection it came with).
type Wheel = (String, String, Option<f32>, u64);

/// After a hand moves a fader, motor resyncs leave it alone for this long.
const HAND_HOLD: Duration = Duration::from_millis(1500);
/// Largest change one encoder message may carry; anything bigger is ignored.
const MAX_ENCODER_STEP: i32 = 12;
/// Ignore Eos echoes of a fader for this long after we last moved it, so a
/// late echo can't drag the motor back while someone is holding the fader.
/// After a locked fader is let go, how long before its motor goes back.
const LOCK_SNAP_AFTER: Duration = Duration::from_millis(400);
const ECHO_GUARD: Duration = Duration::from_millis(300);
/// After we drive a motor, ignore what that fader reports for this long:
/// it's the motor travelling, not a person.
const MOTOR_SETTLE: Duration = Duration::from_millis(600);
/// Once settled, positions this close to the motor target are still the motor
/// (motors often stop a little short or hunt around the target).
const MOTOR_DEADBAND: f32 = 0.07;
const EOS_PING_EVERY: Duration = Duration::from_secs(2);
/// Eos counts as online if it said anything within this window.
pub const EOS_ONLINE_WINDOW: Duration = Duration::from_secs(5);
/// Half a GO-button flash.
const GO_FLASH: Duration = Duration::from_millis(450);
/// How often to look for unplugged / replugged surfaces.
const MIDI_CHECK_EVERY: Duration = Duration::from_secs(1);
/// Attribute and softkey names arrive one by one; log them once they settle.
const NAMES_LOG_AFTER: Duration = Duration::from_millis(500);
const LOG_LINES: usize = 400;

// ---------------------------------------------------------------------------
// Status shared with the UI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Event,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub time: String,
    pub kind: LogKind,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct FaderView {
    pub level: f32,
    pub bumped: bool,
    /// A non-motor fader that hasn't caught up with the Eos level yet.
    pub waiting_pickup: bool,
    pub touched: Option<Instant>,
    /// What Eos has on it (its scribble strip), "" = nothing.
    pub name: String,
}

#[derive(Debug, Default, Clone)]
pub struct Status {
    pub running: bool,
    /// The surface was unplugged (or its USB dropped); the bridge waits for it
    /// and carries on by itself when it's back.
    pub surface_lost: bool,
    /// Keep log lines out of the terminal: the programming surface's lines
    /// that matter are copied into the main log, which prints them once.
    pub quiet: bool,
    pub error: Option<String>,
    pub device_name: String,
    pub midi_in: String,
    pub midi_out: String,
    pub eos_target: String,
    pub eos_last_rx: Option<Instant>,
    pub osc_rx: u64,
    pub osc_tx: u64,
    pub page: i32,
    pub selected: u32,
    pub faders: Vec<FaderView>,
    pub params: BTreeMap<String, f32>,
    /// Pad-grid mode showing on the surface ("" = virtual faders).
    pub pad_mode: String,
    /// The surface is locked: its controls do nothing until unlocked.
    pub locked: bool,
    /// The show open on Eos (its file name), if known.
    pub show_name: String,
    /// Users Eos lists for the show, and the OSC user the bridge acts as.
    pub users: Vec<eos::EosUser>,
    pub eos_user: u32,
    /// The OSC user's command line, as Eos shows it.
    pub cmd_line: String,
    /// What the surface's status lights show, top first.
    pub lights: Vec<crate::devices::Light>,
    /// RGB colours shown on pads (the lock icon), over `surface`.
    pub surface_rgb: HashMap<String, [u8; 3]>,
    /// Pad names in modes that label their pads (the attributes page).
    pub pad_labels: HashMap<String, String>,
    /// Last value sent to each control's LED / motor (mirrors the surface).
    pub surface: HashMap<String, u8>,
    /// What the surface's screen shows (128 x 64, one byte per pixel), if it has one.
    pub screen: Vec<u8>,
    /// Playback: the active and pending cue of the selected cue list.
    pub cue_active: Option<eos::CueInfo>,
    pub cue_pending: Option<eos::CueInfo>,
    pub cue_progress: Option<f32>,
    /// Each mapped parameter's value as Eos shows it on its encoder, e.g. "120".
    pub param_text: BTreeMap<String, String>,
    /// Last control touched on the surface (drives learn mode and highlights).
    pub last_control: Option<(ControlEvent, Instant)>,
    pub activity: HashMap<String, Instant>,
    /// While true, surface events are recorded but not sent to Eos.
    pub learn: bool,
    /// Lowest and highest raw value seen from absolute controls (calibration).
    pub raw_seen: HashMap<String, (u8, u8)>,
    /// Set when Ctrl+C / SIGTERM arrives so the UI can close itself.
    pub quit_requested: bool,
    pub log: VecDeque<LogLine>,
}

impl Status {
    pub fn eos_online(&self) -> bool {
        self.eos_last_rx
            .is_some_and(|t| t.elapsed() < EOS_ONLINE_WINDOW)
    }

    pub fn push_log(&mut self, kind: LogKind, text: impl Into<String>) {
        let text = text.into();
        match kind {
            _ if self.quiet => {}
            LogKind::Error => error!("{text}"),
            LogKind::Warn => warn!("{text}"),
            LogKind::Info => info!("{text}"),
            LogKind::Event => debug!("{text}"),
        }
        if self.log.len() >= LOG_LINES {
            self.log.pop_front();
        }
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        self.log.push_back(LogLine { time, kind, text });
    }
}

pub type Shared = Arc<Mutex<Status>>;

pub fn lock(s: &Shared) -> MutexGuard<'_, Status> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Core behaviour
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
struct Pickup {
    latched: bool,
    last: Option<f32>,
}

#[derive(Debug, Default, Clone)]
struct ParamState {
    /// Working value the encoders move (0..1).
    scratch: Option<f32>,
    /// Last value Eos reported.
    eos: Option<f32>,
    /// Waiting for Eos to tell us the real value.
    resync: bool,
}

pub struct Core {
    device: Box<dyn Device>,
    mapping: Mapping,
    by_control: HashMap<String, Vec<usize>>,
    levels: HashMap<u32, f32>,
    last_sent: HashMap<u32, Instant>,
    /// Where we last told each motor fader to go, and when.
    /// Also the closest the fader has reported being to that target since.
    motor_targets: HashMap<String, (f32, Instant, f32)>,
    pickup: HashMap<usize, Pickup>,
    bumps: HashMap<u32, f32>,
    enc_prev: HashMap<String, u8>,
    params: BTreeMap<String, ParamState>,
    /// Encoder wheels Eos lists for the selection: index -> (name, shown value, value).
    wheels: BTreeMap<u32, Wheel>,
    /// Faders a hand is on right now (from the surface's touch sensors).
    touched: std::collections::HashSet<String>,
    /// The surface has reported touch at least once, so touch can be trusted.
    touch_seen: bool,
    /// Eos's text for the current selection, and a counter bumped when it changes.
    active_chan: Option<String>,
    selection_gen: u64,
    /// Last position sent to each parameter fader's motor (layer B).
    param_motor: HashMap<String, u8>,
    /// Pad-grid mode: "" = virtual faders, or cp/fp/bp/ip/preset/pages.
    pad_mode: String,
    /// A second surface used only as a programming keypad beside the main one:
    /// always shows the keypad and never touches Eos faders or the fader page.
    pub prog_only: bool,
    /// Surface lock: when it locked, sequence progress, and timers.
    locked: Option<Instant>,
    lock_seq: (usize, Option<Instant>),
    lock_snap_due: Option<Instant>,
    lock_frame_due: Option<Instant>,
    /// Status screen: when to redraw, the last picture sent, the knob being shown.
    screen_due: Option<Instant>,
    screen_last: Vec<u8>,
    screen_sent: Option<Instant>,
    /// Buttons held right now (for the keypad chord), and the pad mode from
    /// before the chord's first button was pressed.
    held: std::collections::HashSet<String>,
    chord_prev: Option<String>,
    /// Attributes page: the Eos wheel on knob 1 (knobs 2-4 take the next ones).
    attr_first: Option<u32>,
    /// Softkey labels from Eos, by softkey number.
    softkeys: BTreeMap<u32, String>,
    /// When to log the attribute / softkey names Eos sent (once they settle),
    /// and what was logged last, so unchanged lists aren't repeated.
    names_log_due: Option<Instant>,
    names_logged: (String, String),
    /// GO buttons flash while a cue is waiting to go: next toggle, and phase.
    go_flash_due: Option<Instant>,
    go_flash_on: bool,
    lights_due: Option<Instant>,
    lights_flash: bool,
    lights_sent: Vec<crate::devices::Light>,
    /// Buttons and pads held down right now.
    down: std::collections::HashSet<String>,
    knob_shown: Option<(String, Option<Instant>)>,
    /// The console's own lockout, as last reported or set.
    eos_locked: Option<bool>,
    /// Palettes / presets by kind: list position -> (number, label).
    palettes: HashMap<String, BTreeMap<u32, (String, String)>>,
    /// Fader pages known to have something on them.
    page_content: BTreeMap<u32, bool>,
    scan: Option<modes::PageScan>,
    last_scan: Option<Instant>,
    /// When a hand last moved each fader (resync leaves those alone).
    last_hand: HashMap<String, Instant>,
    /// Which layer the surface was last used on ("b" for X-Touch layer B).
    layer_b: bool,
    selected: u32,
    page: i32,
    pub page_sync_due: Option<Instant>,
    /// Eos user number the bridge acts as.
    pub eos_user: u32,
    pub osc_out: Vec<OscMessage>,
    pub midi_out: Vec<Vec<u8>>,
    status: Shared,
}

/// Change in steps from an encoder: works for absolute (0..127, wrapping) and
/// relative (centre 64) encoders, like the Node version.
pub fn encoder_delta(curr: u8, prev: Option<u8>) -> i32 {
    match prev {
        None => curr as i32 - 64,
        Some(p) => {
            let mut d = curr as i32 - p as i32;
            if d > 64 {
                d -= 128;
            }
            if d < -64 {
                d += 128;
            }
            d
        }
    }
}

fn crossed(prev: Option<f32>, curr: f32, target: f32, tol: f32) -> bool {
    match prev {
        None => (curr - target).abs() <= tol,
        Some(p) => target >= p.min(curr) - tol && target <= p.max(curr) + tol,
    }
}

fn to7(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 127.0).round() as u8
}

impl Core {
    pub fn new(device: Box<dyn Device>, mapping: Mapping, status: Shared) -> Self {
        let mut core = Self {
            device,
            mapping: mapping.clone(),
            by_control: HashMap::new(),
            levels: HashMap::new(),
            last_sent: HashMap::new(),
            motor_targets: HashMap::new(),
            pickup: HashMap::new(),
            bumps: HashMap::new(),
            enc_prev: HashMap::new(),
            params: BTreeMap::new(),
            wheels: BTreeMap::new(),
            touched: Default::default(),
            touch_seen: false,
            active_chan: None,
            selection_gen: 0,
            param_motor: HashMap::new(),
            last_hand: HashMap::new(),
            pad_mode: String::new(),
            prog_only: false,
            locked: None,
            lock_seq: (0, None),
            lock_snap_due: None,
            lock_frame_due: None,
            screen_due: None,
            screen_last: Vec::new(),
            screen_sent: None,
            held: Default::default(),
            chord_prev: None,
            attr_first: None,
            softkeys: BTreeMap::new(),
            names_log_due: None,
            // Nothing logged yet: the first lists are logged even if empty,
            // which shows whether Eos sends them at all.
            names_logged: ("-".into(), "-".into()),
            go_flash_due: None,
            go_flash_on: false,
            lights_due: None,
            lights_flash: false,
            lights_sent: vec![],
            down: Default::default(),
            knob_shown: None,
            eos_locked: None,
            palettes: HashMap::new(),
            page_content: BTreeMap::new(),
            scan: None,
            last_scan: None,
            layer_b: false,
            selected: 0,
            page: 1,
            page_sync_due: None,
            eos_user: 1,
            osc_out: vec![],
            midi_out: vec![],
            status,
        };
        core.install(mapping);
        core
    }

    fn install(&mut self, mapping: Mapping) {
        self.by_control.clear();
        self.motor_targets.clear();
        self.pickup.clear();
        self.params.clear();
        for (i, b) in mapping.bindings.iter().enumerate() {
            self.by_control
                .entry(b.control.clone())
                .or_default()
                .push(i);
            if let Action::Param { path, .. } = &b.action {
                self.params.entry(path.clone()).or_default();
            }
        }
        let count = mapping.file.fader_bank.count as usize;
        {
            let mut st = lock(&self.status);
            st.faders = vec![FaderView::default(); count];
            st.page = self.page;
        }
        self.mapping = mapping;
    }

    fn bank(&self) -> u32 {
        self.mapping.file.fader_bank.index
    }

    fn osc(&mut self, m: OscMessage) {
        self.osc_out.push(m);
    }

    fn feedback(&mut self, control: &str, value: u8) {
        // While locked the surface shows the lock; motors still follow Eos.
        if self.locked.is_some() && !self.device.is_motor(control) {
            return;
        }
        self.feedback_raw(control, value);
    }

    fn feedback_raw(&mut self, control: &str, value: u8) {
        let msgs = self.device.encode(&Feedback {
            control: control.to_string(),
            value,
        });
        if !msgs.is_empty() {
            // Mirror what the surface shows, for the on-screen pad grid.
            lock(&self.status)
                .surface
                .insert(control.to_string(), value);
        }
        self.midi_out.extend(msgs);
    }

    fn log(&self, kind: LogKind, text: impl Into<String>) {
        lock(&self.status).push_log(kind, text);
    }

    fn set_fader_view(&self, n: u32, f: impl FnOnce(&mut FaderView)) {
        let mut st = lock(&self.status);
        if let Some(v) = st.faders.get_mut(n.saturating_sub(1) as usize) {
            f(v);
        }
    }

    /// Move every motor fader bound to Eos fader `n`.
    fn motors(&mut self, n: u32, level: f32) {
        let controls: Vec<String> = self
            .mapping
            .bindings
            .iter()
            .filter(|b| b.motor && b.action == Action::Fader(n))
            .map(|b| b.control.clone())
            .collect();
        let now = Instant::now();
        for c in controls {
            let raw = self.mapping.file.to_surface(&c, level);
            self.motor_targets.insert(c.clone(), (level, now, f32::MAX));
            self.feedback(&c, raw);
        }
    }

    /// True if this fader report is the motor moving, not someone's hand.
    fn is_motor_echo(&mut self, control: &str, phys: f32, now: Instant) -> bool {
        // A surface with touch sensors says for certain whether a hand is on it.
        if self.touch_seen && self.device.knows(&format!("{control}.touch")) {
            if self.touched.contains(control) {
                self.motor_targets.remove(control);
                return false;
            }
            return true;
        }
        let Some(&(target, at, closest)) = self.motor_targets.get(control) else {
            return false;
        };
        let d = (phys - target).abs();
        // Still travelling, close enough, or still closing in on the target (a slow
        // motor, or one with short travel like fader 9): that's the motor, not a hand.
        if now.saturating_duration_since(at) < MOTOR_SETTLE
            || d <= MOTOR_DEADBAND
            || d < closest - 0.005
        {
            if let Some(t) = self.motor_targets.get_mut(control) {
                t.2 = closest.min(d);
            }
            return true;
        }
        // Moved away from the target after the motor got there: a person has taken over.
        self.motor_targets.remove(control);
        false
    }

    fn send_fader(&mut self, n: u32, level: f32, now: Instant) {
        let bank = self.bank();
        self.osc(cmd::set_fader(bank, n, level));
        self.last_sent.insert(n, now);
    }

    fn static_colours(&mut self) {
        let lit: Vec<(String, u8)> = self
            .mapping
            .bindings
            .iter()
            .filter(|b| !matches!(b.action, Action::FaderStep { .. }))
            .filter(|b| b.when != Condition::Keypad)
            .filter_map(|b| b.color.map(|c| (b.control.clone(), c)))
            .collect();
        for (c, v) in lit {
            self.feedback(&c, v);
        }
        let strips: std::collections::BTreeSet<u32> = self
            .mapping
            .bindings
            .iter()
            .filter_map(|b| match b.action {
                Action::FaderStep { fader, .. } => Some(fader),
                _ => None,
            })
            .collect();
        for n in strips {
            self.refresh_strip(n);
        }
    }

    /// Light a virtual fader made of pads: lit up to the fader's level, the
    /// top lit pad in its active colour, the rest off (as the Node Launchpad
    /// bridge did: blue with a red top).
    fn refresh_strip(&mut self, n: u32) {
        if self.mode_active() {
            return; // the grid is showing something else
        }
        // While bumped the fader is at full in Eos.
        let level = if self.bumps.contains_key(&n) {
            1.0
        } else {
            self.levels.get(&n).copied().unwrap_or(0.0)
        };
        for (control, v) in strip_colours(&self.mapping, n, level) {
            self.feedback(&control, v);
        }
    }

    fn page_ring(&mut self) {
        if let Some(ring) = self.mapping.file.feedback.page_ring.clone() {
            // 16 ring positions, one segment per page (as the Node version).
            let idx = (self.page - 1).clamp(0, 15) as u8;
            self.feedback(&ring, idx * 8);
        }
    }

    pub fn startup(&mut self) {
        // Log what Eos named (or that it named nothing) a moment after connecting.
        self.names_log_due = Some(Instant::now() + Duration::from_secs(3));
        self.midi_out.extend(self.device.init_messages());
        let (bank, count) = (self.bank(), self.mapping.file.fader_bank.count);
        self.osc(cmd::set_user(self.eos_user));
        self.osc(cmd::subscribe());
        self.osc(cmd::ping());
        if !self.prog_only {
            self.osc(cmd::fader_bank_config(bank, count));
        }
        self.osc(cmd::get_selected_count());
        self.osc(cmd::get_show_path());
        self.osc(cmd::get_user_list());
        self.static_colours();
        self.page_ring();
        self.refresh_rings();
        self.midi_out.extend(self.device.encode_mode(""));
        self.go_flash_due = Some(Instant::now());
        self.lights_sent.clear();
        self.lights_update(Instant::now());
        if self.prog_only {
            self.set_mode("keypad".into(), Instant::now());
        }
        if self.device.has_screen() {
            self.screen_due = Some(Instant::now());
            self.screen_tick(Instant::now());
        }
    }

    /// The surface was plugged in again: set it up and show everything it
    /// showed before (lights, modes, screen, motors), as Eos has it now.
    pub fn surface_back(&mut self, now: Instant) {
        // Nothing is held on a surface that just came back.
        self.down.clear();
        self.held.clear();
        self.touched.clear();
        self.last_hand.clear();
        self.midi_out.extend(self.device.init_messages());
        self.midi_out
            .extend(self.device.encode_mode(&self.pad_mode));
        self.static_colours();
        self.page_ring();
        self.refresh_rings();
        let levels: Vec<(u32, f32)> = self.levels.iter().map(|(k, v)| (*k, *v)).collect();
        for (n, l) in levels {
            self.motors(n, l);
        }
        if self.mode_active() {
            self.draw_mode();
        }
        self.go_flash_due = Some(now);
        self.lights_sent.clear();
        self.lights_update(now);
        if self.device.has_screen() {
            self.screen_last.clear();
            self.screen_due = Some(now);
        }
        if self.locked.is_some() {
            self.lock_frame_due = Some(now);
        }
    }

    /// Swap in a new mapping without restarting the connection.
    pub fn set_mapping(&mut self, mapping: Mapping) {
        let old_count = self.mapping.file.fader_bank.count;
        self.install(mapping);
        self.bumps.clear();
        self.enc_prev.clear();
        if self.mapping.file.fader_bank.count != old_count && !self.prog_only {
            let (bank, count) = (self.bank(), self.mapping.file.fader_bank.count);
            self.osc(cmd::fader_bank_config(bank, count));
        }
        self.static_colours();
        self.page_ring();
        self.refresh_rings();
        let levels: Vec<(u32, f32)> = self.levels.iter().map(|(k, v)| (*k, *v)).collect();
        for (n, l) in levels {
            self.motors(n, l);
        }
        self.lights_update(Instant::now());
        let name = self.mapping.file.name.clone();
        self.log(LogKind::Info, format!("Mapping loaded: {name}"));
    }

    /// Switch the OSC user and re-read that user's selection.
    pub fn set_user(&mut self, user: u32) {
        if user == self.eos_user {
            return;
        }
        self.eos_user = user;
        {
            let mut st = lock(&self.status);
            st.eos_user = user;
            st.cmd_line.clear();
        }
        self.osc(cmd::set_user(user));
        self.osc(cmd::get_selected_count());
        self.log(LogKind::Info, format!("Acting as Eos user {user}"));
    }

    pub fn poll(&mut self) {
        self.osc(cmd::get_selected_count());
        self.osc(cmd::get_show_path());
        self.osc(cmd::get_user_list());
        self.resync_motors(Instant::now());
    }

    /// Send every motor fader its current level again. The X-Touch ignores
    /// motor values for the layer it isn't showing, so after a layer switch the
    /// faders would otherwise sit at old positions until Eos changed them again.
    /// Faders under (or recently under) a hand are left alone.
    pub fn resync_motors(&mut self, now: Instant) {
        let busy = |c: &str,
                    touched: &std::collections::HashSet<String>,
                    last: &HashMap<String, Instant>| {
            touched.contains(c)
                || last
                    .get(c)
                    .is_some_and(|t| now.saturating_duration_since(*t) < HAND_HOLD)
        };
        let faders: Vec<(String, u32)> = self
            .mapping
            .bindings
            .iter()
            .filter(|b| b.motor)
            .filter_map(|b| match b.action {
                Action::Fader(n) => Some((b.control.clone(), n)),
                _ => None,
            })
            .collect();
        for (control, n) in faders {
            if busy(&control, &self.touched, &self.last_hand) || self.bumps.contains_key(&n) {
                continue;
            }
            let Some(&level) = self.levels.get(&n) else {
                continue;
            };
            let raw = self.mapping.file.to_surface(&control, level);
            self.motor_targets
                .insert(control.clone(), (level, now, f32::MAX));
            self.feedback(&control, raw);
        }
        let held: Vec<String> = self
            .param_motor
            .keys()
            .filter(|c| busy(c, &self.touched, &self.last_hand))
            .cloned()
            .collect();
        self.param_motor.retain(|c, _| held.contains(c));
        self.sync_param_faders();
    }

    pub fn ping(&mut self) {
        self.osc(cmd::ping());
    }

    pub fn on_midi(&mut self, bytes: &[u8], now: Instant) {
        if let Some(ev) = self.device.decode(bytes) {
            self.on_control(ev, now);
        }
    }

    pub fn on_control(&mut self, ev: ControlEvent, now: Instant) {
        self.control_event(ev, now);
        self.screen_dirty(now);
        self.lights_update(now);
    }

    fn control_event(&mut self, ev: ControlEvent, now: Instant) {
        // Layer switch (program change, or the first control used on the other
        // layer): put the faders where Eos says they should be.
        let on_b = ev.control.contains(".b.");
        if ev.control.starts_with("program.")
            || (on_b != self.layer_b && self.device.knows(&ev.control))
        {
            self.layer_b = if ev.control.starts_with("program.") {
                ev.control == "program.1"
            } else {
                on_b
            };
            // Don't drive the fader the hand has just landed on.
            if let (Some(f), EventKind::Press) = (ev.control.strip_suffix(".touch"), ev.kind) {
                self.touched.insert(f.to_string());
            }
            self.resync_motors(now);
        }
        // Touch sensors only tell us a hand is on a fader; they aren't mapped.
        if let Some(fader) = ev.control.strip_suffix(".touch") {
            if fader.starts_with("knob.") {
                self.knob_touch(fader, matches!(ev.kind, EventKind::Press), now);
            }
            self.touch_seen = true;
            match ev.kind {
                EventKind::Press => {
                    self.touched.insert(fader.to_string());
                }
                _ => {
                    self.touched.remove(fader);
                    if self.locked.is_some() {
                        self.lock_snap_due = Some(now + LOCK_SNAP_AFTER);
                    }
                }
            }
            return;
        }
        let learn = {
            let mut st = lock(&self.status);
            st.activity.insert(ev.control.clone(), now);
            st.last_control = Some((ev.clone(), now));
            if let EventKind::Absolute(v) = ev.kind {
                let raw = to7(v);
                let e = st.raw_seen.entry(ev.control.clone()).or_insert((raw, raw));
                *e = (e.0.min(raw), e.1.max(raw));
            }
            st.learn
        };
        if learn {
            return;
        }
        // The lock sequence, and nothing else while locked.
        if self.lock_input(&ev, now) {
            return;
        }
        match ev.kind {
            EventKind::Press => {
                self.down.insert(ev.control.clone());
            }
            EventKind::Release => {
                self.down.remove(&ev.control);
            }
            _ => {}
        }
        // Buttons held together can toggle the programming keypad.
        if self.keypad_chord(&ev, now) {
            return;
        }
        // The attributes page puts the chosen Eos wheels on the knobs.
        if self.attr_knob(&ev) {
            return;
        }
        // A palette / page view on the grid takes the pads over.
        if self.mode_pad(&ev.control, ev.kind == EventKind::Press, now) {
            return;
        }
        let keypad = self.pad_mode == "keypad";
        // Keypad pads: find the key this pad shows (the number pad may be moved).
        let lookup = match (keypad, ev.control.starts_with("pad.")) {
            (true, true) => {
                let cols = self.device.grid().map_or(8, |g| g.1);
                self.mapping
                    .keypad_logical(&ev.control, cols)
                    .unwrap_or_default()
            }
            _ => ev.control.clone(),
        };
        let Some(idxs) = self.by_control.get(&lookup).cloned() else {
            debug!("unmapped control {} {:?}", ev.control, ev.kind);
            return;
        };
        // SHIFT held: a control's shift binding, if it has one, replaces the rest.
        let shift = self.down.contains("button.shift")
            && idxs.iter().any(|&i| self.mapping.bindings[i].shift);
        for i in idxs {
            let b = &self.mapping.bindings[i];
            if b.shift != shift {
                continue;
            }
            let ok = match b.when {
                // While the keypad shows, it replaces the pads' usual jobs.
                _ if keypad && b.control.starts_with("pad.") => b.when == Condition::Keypad,
                Condition::Always => true,
                Condition::FixtureSelected => self.has_selection(),
                Condition::NothingSelected => !self.has_selection(),
                Condition::Keypad => keypad,
            };
            if !ok {
                continue;
            }
            let (action, control) = (b.action.clone(), b.control.clone());
            let (color, color_active) = (b.color, b.color_active);
            // Light the pad that was pressed (a keypad key may sit elsewhere in the file).
            let lit = ev.control.clone();
            let strip_pad = matches!(action, Action::FaderStep { .. } | Action::Mode { .. });
            match ev.kind {
                _ if strip_pad => {}
                EventKind::Press => {
                    if let Some(c) = color_active {
                        self.feedback(&lit, c);
                    }
                }
                EventKind::Release if color_active.is_some() => {
                    self.feedback(&lit, color.unwrap_or(0));
                }
                _ => {}
            }
            self.run_action(i, &action, &control, ev.kind, now);
        }
    }

    fn run_action(
        &mut self,
        i: usize,
        action: &Action,
        control: &str,
        kind: EventKind,
        now: Instant,
    ) {
        use EventKind::*;
        // A programming surface leaves the faders and their page to the main one.
        if self.prog_only
            && matches!(
                action,
                Action::Fader(_)
                    | Action::FaderStep { .. }
                    | Action::Bump(_)
                    | Action::BankUp
                    | Action::BankDown
            )
        {
            return;
        }
        match (action, kind) {
            (Action::Fader(n), Absolute(v)) => self.fader_move(i, *n, v, now),
            (Action::Mode { .. }, Press | Release) if self.mode_button_hidden(control) => {}
            (Action::Mode { mode, hold }, Press) => self.mode_button(mode, *hold, true, now),
            (Action::Mode { mode, hold }, Release) => self.mode_button(mode, *hold, false, now),
            (Action::FaderStep { fader, step, steps }, Press) => {
                let (level, _) = Action::step_levels(*step, *steps);
                self.levels.insert(*fader, level);
                self.send_fader(*fader, level, now);
                self.set_fader_view(*fader, |v| {
                    v.level = level;
                    v.touched = Some(now);
                });
                self.refresh_strip(*fader);
            }
            (Action::Bump(n), Press) => self.bump_on(*n, now),
            (Action::Bump(n), Release) => self.bump_off(*n, now),
            (Action::Param { path, step }, Encoder(raw)) => {
                self.param_turn(control, path, *step, raw)
            }
            (Action::Param { path, .. }, Absolute(raw)) => {
                let v = self.mapping.file.from_surface(control, raw);
                // A fader with a touch sensor only counts while a hand is on it, so
                // faders the surface moves by itself (e.g. on a layer change) never
                // change the selection.
                if self.device.knows(&format!("{control}.touch")) && !self.touched.contains(control)
                {
                    return;
                }
                self.last_hand.insert(control.to_string(), Instant::now());
                self.osc(cmd::set_param(path, v));
                if let Some(p) = self.params.get_mut(path) {
                    p.scratch = Some(v);
                }
                lock(&self.status).params.insert(path.clone(), v);
            }
            (Action::Key(k), Press) => {
                self.osc(cmd::key(k));
                self.log(LogKind::Event, format!("Key {k}"));
            }
            (Action::BankUp, Press) => self.page_by(1, now),
            (Action::BankDown, Press) => self.page_by(-1, now),
            // Relative knobs (Akai Fire): turn to page, nudge a fader, or turn a wheel.
            (Action::BankUp, Turn(d)) => self.page_by(d.signum(), now),
            (Action::BankDown, Turn(d)) => self.page_by(-d.signum(), now),
            (Action::Fader(n), Turn(d)) => self.fader_nudge(*n, d, now),
            (Action::Param { path, step }, Turn(d)) => {
                let d = d.clamp(-MAX_ENCODER_STEP, MAX_ENCODER_STEP);
                self.wheel_ticks(path, d, *step < 0.01);
            }
            (Action::Sub(n), Absolute(v)) => self.osc(cmd::sub_level(*n, v)),
            (Action::Sub(n), Press) => self.osc(cmd::sub_fire(*n, true)),
            (Action::Sub(n), Release) => self.osc(cmd::sub_fire(*n, false)),
            (Action::Macro(n), Press) => {
                self.osc(cmd::macro_fire(*n));
                self.log(LogKind::Event, format!("Macro {n}"));
            }
            (Action::Cmd(text), Press) => {
                self.osc(cmd::new_command(text));
                self.log(LogKind::Event, format!("Command: {text}"));
            }
            (Action::Osc { addr, args }, Press) => self.osc(OscMessage {
                addr: addr.clone(),
                args: args.clone(),
            }),
            (Action::Osc { addr, args }, Absolute(v)) => {
                let mut args = args.clone();
                args.push(rosc::OscType::Float(v));
                self.osc(OscMessage {
                    addr: addr.clone(),
                    args,
                })
            }
            _ => {}
        }
    }

    fn fader_move(&mut self, i: usize, n: u32, raw01: f32, now: Instant) {
        let phys = self
            .mapping
            .file
            .from_surface(&self.mapping.bindings[i].control, raw01);
        if self.mapping.bindings[i].motor {
            let control = self.mapping.bindings[i].control.clone();
            if self.is_motor_echo(&control, phys, now) {
                return;
            }
        }
        self.last_hand
            .insert(self.mapping.bindings[i].control.clone(), now);
        let tol = self.mapping.file.behaviour.pickup_tolerance;
        // Motor faders are already where Eos is, so they never need pickup
        // (and a motor that stops a little short would otherwise never latch).
        let wants_pickup = self.mapping.bindings[i].pickup && !self.mapping.bindings[i].motor;
        let target = self.levels.get(&n).copied();
        let p = self.pickup.entry(i).or_default();
        let prev = p.last.replace(phys);
        if wants_pickup && !p.latched {
            match target {
                Some(t) if !crossed(prev, phys, t, tol) => {
                    self.set_fader_view(n, |v| {
                        v.waiting_pickup = true;
                        v.touched = Some(now);
                    });
                    return; // still picking up; prevents a jump in Eos
                }
                _ => p.latched = true,
            }
        }
        if let Some(stored) = self.bumps.get_mut(&n) {
            // Moving a fader during its bump changes what the release restores.
            *stored = phys;
            return;
        }
        self.levels.insert(n, phys);
        self.send_fader(n, phys, now);
        self.set_fader_view(n, |v| {
            v.level = phys;
            v.waiting_pickup = false;
            v.touched = Some(now);
        });
    }

    fn bump_on(&mut self, n: u32, now: Instant) {
        if self.bumps.contains_key(&n) {
            return;
        }
        let stored = self.levels.get(&n).copied().unwrap_or(0.0);
        self.bumps.insert(n, stored);
        self.send_fader(n, 1.0, now);
        self.motors(n, 1.0);
        self.set_fader_view(n, |v| {
            v.bumped = true;
            v.level = 1.0;
        });
        self.refresh_strip(n);
        self.log(
            LogKind::Event,
            format!("Bump {n} on (was {:.0}%)", stored * 100.0),
        );
    }

    fn bump_off(&mut self, n: u32, now: Instant) {
        let Some(stored) = self.bumps.remove(&n) else {
            return;
        };
        self.levels.insert(n, stored);
        self.send_fader(n, stored, now);
        self.motors(n, stored);
        self.set_fader_view(n, |v| {
            v.bumped = false;
            v.level = stored;
        });
        self.refresh_strip(n);
        self.log(
            LogKind::Event,
            format!("Bump {n} off, back to {:.0}%", stored * 100.0),
        );
    }

    fn page_by(&mut self, delta: i32, now: Instant) {
        let bank = self.bank();
        self.osc(cmd::fader_page(bank, delta));
        self.page = (self.page + delta).max(1);
        // Non-motor faders no longer match the new page: pick up again.
        let non_motor: Vec<usize> = self
            .mapping
            .bindings
            .iter()
            .enumerate()
            .filter(|(_, b)| matches!(b.action, Action::Fader(_)) && !b.motor)
            .map(|(i, _)| i)
            .collect();
        for i in non_motor {
            if let Some(p) = self.pickup.get_mut(&i) {
                p.latched = false;
            }
        }
        self.page_ring();
        let delay = Duration::from_millis(self.mapping.file.behaviour.page_sync_delay_ms);
        self.page_sync_due = Some(now + delay);
        lock(&self.status).page = self.page;
        self.log(LogKind::Event, format!("Fader page {}", self.page));
    }

    /// GO buttons with a `color_active` flash between it and `color` while Eos
    /// has a pending cue (something to GO to), and rest on `color` otherwise.
    fn go_flash_tick(&mut self, now: Instant) {
        if self.go_flash_due.is_some_and(|t| now < t) {
            return;
        }
        let gos: Vec<(String, u8, u8)> = self
            .mapping
            .bindings
            .iter()
            .filter(|b| matches!(&b.action, Action::Key(k) if k == "go_0"))
            .filter_map(|b| Some((b.control.clone(), b.color?, b.color_active?)))
            .collect();
        if gos.is_empty() {
            self.go_flash_due = None;
            return;
        }
        let pending = lock(&self.status).cue_pending.is_some();
        self.go_flash_on = pending && !self.go_flash_on;
        let keypad = self.pad_mode == "keypad";
        for (c, idle, active) in gos {
            if self.down.contains(&c) || (keypad && c.starts_with("pad.")) {
                continue;
            }
            self.feedback(&c, if self.go_flash_on { active } else { idle });
        }
        self.go_flash_due = Some(now + GO_FLASH);
    }

    /// Called when `page_sync_due` passes: put motors where Eos says they are.
    pub fn tick(&mut self, now: Instant) {
        self.scan_tick(now);
        self.lock_tick(now);
        self.screen_tick(now);
        self.go_flash_tick(now);
        if self.names_log_due.is_some_and(|t| now >= t) {
            self.names_log_due = None;
            self.log_names();
        }
        if self.lights_due.is_some_and(|t| now >= t) {
            self.lights_update(now);
        }
        if self.page_sync_due.is_some_and(|t| now >= t) {
            self.page_sync_due = None;
            let levels: Vec<(u32, f32)> = self
                .levels
                .iter()
                .filter(|(n, _)| !self.bumps.contains_key(n))
                .map(|(k, v)| (*k, *v))
                .collect();
            for (n, l) in levels {
                self.motors(n, l);
            }
        }
    }

    /// Log the selection's attributes and the softkeys, as Eos named them.
    fn log_names(&mut self) {
        let attrs = self
            .wheels
            .iter()
            .map(|(i, w)| format!("{i} {}", w.0))
            .collect::<Vec<_>>()
            .join(", ");
        let keys = self
            .softkeys
            .iter()
            .map(|(i, l)| format!("{i} {l}"))
            .collect::<Vec<_>>()
            .join(", ");
        if attrs != self.names_logged.0 {
            let text = if attrs.is_empty() {
                "none".into()
            } else {
                attrs.clone()
            };
            self.log(LogKind::Info, format!("Eos attributes: {text}"));
        }
        if keys != self.names_logged.1 {
            let text = if keys.is_empty() {
                "none".into()
            } else {
                keys.clone()
            };
            self.log(LogKind::Info, format!("Eos softkeys: {text}"));
        }
        self.names_logged = (attrs, keys);
    }

    /// Turn an Eos encoder wheel by relative ticks: Eos moves on from the
    /// current value, so the encoder can never jump to an old or made-up position.
    fn wheel_ticks(&mut self, path: &str, d: i32, fine: bool) {
        if d == 0 {
            return;
        }
        // Prefer the wheel Eos itself lists for this parameter: it works for
        // every fixture, whatever Eos calls the parameter. Fall back to the name.
        match self.wheel_index(path) {
            Some(index) => self.osc(cmd::active_wheel(index, d, fine)),
            None => self.osc(cmd::wheel(path, d, fine)),
        }
    }

    /// A relative knob on a fader: 1% per tick.
    fn fader_nudge(&mut self, n: u32, d: i32, now: Instant) {
        let level = (self.levels.get(&n).copied().unwrap_or(0.0) + d as f32 * 0.01).clamp(0.0, 1.0);
        self.levels.insert(n, level);
        self.send_fader(n, level, now);
        self.set_fader_view(n, |v| {
            v.level = level;
            v.touched = Some(now);
        });
        self.refresh_strip(n);
        self.motors(n, level);
    }

    fn param_turn(&mut self, control: &str, path: &str, step: f32, raw: u8) {
        let prev = self.enc_prev.insert(control.to_string(), raw);
        let d = match prev {
            Some(_) => encoder_delta(raw, prev),
            // First message after a reset: only trust it if it looks like a
            // nudge from the centre, otherwise just learn where the knob is.
            None if (raw as i32 - 64).abs() <= 8 => raw as i32 - 64,
            None => 0,
        };
        // One message is one small turn. A big jump is the knob's stored value
        // changing (layer switch, re-centre), not a hand: never pass it on.
        let d = if d.abs() > MAX_ENCODER_STEP { 0 } else { d };
        self.wheel_ticks(path, d, step < 0.01);
        // Absolute-mode encoders stop at 0 and 127: put the knob back in the
        // middle before it gets there so it turns forever.
        if !(8..=119).contains(&raw) {
            let before = self.midi_out.len();
            self.feedback(control, 64);
            if self.midi_out.len() > before {
                self.enc_prev.insert(control.to_string(), 64);
            }
        }
    }

    /// Something is selected in Eos: either it told us a channel count, or it
    /// is showing encoder wheels for a selection (a backup for when the count
    /// doesn't arrive).
    fn has_selection(&self) -> bool {
        self.selected > 0 || !self.wheels.is_empty()
    }

    /// The best wheel Eos lists for a parameter (the parameter itself, or a stand-in
    /// such as the colour wheel for hue).
    fn best_wheel(&self, path: &str) -> Option<(u32, &Wheel)> {
        self.wheels
            .iter()
            .filter_map(|(i, w)| eos::wheel_rank(path, &w.0).map(|r| (r, *i, w)))
            .min_by_key(|(r, i, _)| (*r, *i))
            .map(|(_, i, w)| (i, w))
    }

    fn wheel_index(&self, path: &str) -> Option<u32> {
        self.best_wheel(path).map(|(i, _)| i)
    }

    /// Show the selection's parameter values (from Eos's encoder wheels) in the UI.
    fn publish_wheels(&mut self) {
        let mut text = BTreeMap::new();
        let mut values = BTreeMap::new();
        for path in self.params.keys() {
            if let Some((_, (name, shown, value, _))) = self.best_wheel(path) {
                text.insert(path.clone(), shown.clone());
                let v = value.or_else(|| shown.parse().ok());
                let exact = eos::wheel_rank(path, name) == Some(0);
                let norm = match path.as_str() {
                    _ if !exact => None,
                    "color/hue" => v.map(|v| v / 360.0),
                    "color/sat" => v.map(|v| v / 100.0),
                    _ => None,
                };
                if let Some(n) = norm {
                    values.insert(path.clone(), n.clamp(0.0, 1.0));
                }
            }
        }
        {
            let mut st = lock(&self.status);
            st.param_text = text;
            st.params = values;
        }
        self.sync_param_faders();
    }

    /// Motorised faders bound to a parameter (X-Touch layer B) follow the
    /// selection: they pull the selection's levels from Eos, and drop to the
    /// bottom when nothing is selected. A fader under a hand is left alone.
    fn sync_param_faders(&mut self) {
        let faders: Vec<(String, String)> = self
            .mapping
            .bindings
            .iter()
            .filter(|b| b.motor)
            .filter_map(|b| match &b.action {
                Action::Param { path, .. } => Some((b.control.clone(), path.clone())),
                _ => None,
            })
            .collect();
        let selected = self.has_selection();
        for (control, path) in faders {
            if self.touched.contains(&control) {
                continue;
            }
            let level = if !selected {
                Some(0.0)
            } else {
                self.best_wheel(&path)
                    .and_then(|(_, (name, shown, value, _))| {
                        // Only levels Eos shows as a percentage map onto a fader.
                        let percent = !matches!(
                            path.as_str(),
                            "pan"
                                | "tilt"
                                | "zoom"
                                | "color/hue"
                                | "ctc"
                                | "color_wheel"
                                | "gobo"
                                | "gobo_rotate"
                        );
                        (percent && eos::wheel_rank(&path, name) == Some(0))
                            .then(|| {
                                value.or_else(|| shown.trim_end_matches('%').trim().parse().ok())
                            })
                            .flatten()
                            .map(|v| (v / 100.0).clamp(0.0, 1.0))
                    })
            };
            let Some(level) = level else { continue };
            let raw = self.mapping.file.to_surface(&control, level);
            if self.param_motor.get(&control) != Some(&raw) {
                self.param_motor.insert(control.clone(), raw);
                self.feedback(&control, raw);
            }
        }
    }

    /// LED rings on parameter encoders: centred and lit when the encoder will
    /// do something, dark when it's waiting for a selection.
    fn refresh_rings(&mut self) {
        let mut seen = std::collections::HashSet::new();
        let rings: Vec<(String, bool)> = self
            .mapping
            .bindings
            .iter()
            .filter(|b| matches!(b.action, Action::Param { .. }))
            .filter(|b| seen.insert(b.control.clone()))
            .map(|b| {
                let active = match b.when {
                    Condition::Always => true,
                    Condition::FixtureSelected => self.has_selection(),
                    Condition::NothingSelected => !self.has_selection(),
                    Condition::Keypad => false,
                };
                (b.control.clone(), active)
            })
            .collect();
        for (c, active) in rings {
            let v = if active { 64 } else { 0 };
            self.feedback(&c, v);
            self.enc_prev.insert(c, v);
        }
    }

    pub fn on_eos(&mut self, ev: EosEvent, now: Instant) {
        self.eos_event(ev, now);
        self.screen_dirty(now);
        self.lights_update(now);
    }

    fn eos_event(&mut self, ev: EosEvent, now: Instant) {
        match ev {
            EosEvent::Connected => {
                // New TCP session: Eos forgets subscriptions, so set them up again.
                let (bank, count) = (self.bank(), self.mapping.file.fader_bank.count);
                self.osc(cmd::set_user(self.eos_user));
                self.osc(cmd::subscribe());
                self.osc(cmd::ping());
                if !self.prog_only {
                    self.osc(cmd::fader_bank_config(bank, count));
                }
                self.osc(cmd::get_selected_count());
                self.osc(cmd::get_show_path());
                self.osc(cmd::get_user_list());
                self.log(LogKind::Info, "Connected to Eos");
                return;
            }
            EosEvent::Disconnected(why) => {
                let mut st = lock(&self.status);
                st.eos_last_rx = None;
                st.push_log(LogKind::Warn, why);
                return;
            }
            _ => {}
        }
        {
            let mut st = lock(&self.status);
            let first = st
                .eos_last_rx
                .is_none_or(|t| t.elapsed() >= EOS_ONLINE_WINDOW);
            st.eos_last_rx = Some(now);
            st.osc_rx += 1;
            if first {
                st.push_log(LogKind::Info, "Eos is talking to us");
            }
        }
        match ev {
            EosEvent::FaderLevel { bank, index, level } if bank == self.bank() => {
                self.eos_fader(index, level, now)
            }
            EosEvent::Param { path, value } => {
                let mut shown = vec![];
                for (p, st) in self.params.iter_mut() {
                    if path == *p || path.starts_with(&format!("{p}/")) {
                        st.eos = Some(value);
                        if st.resync {
                            st.scratch = Some(value);
                            st.resync = false;
                        }
                        shown.push(p.clone());
                    }
                }
                let mut s = lock(&self.status);
                for p in shown {
                    s.params.insert(p, value);
                }
            }
            EosEvent::Wheel {
                index,
                label,
                value,
            } => {
                let before = self.has_selection();
                // First wheel of a new selection: forget the old list, so an index
                // that used to be (say) Iris can't turn whatever sits there now.
                let gen = self.selection_gen;
                self.wheels.retain(|_, w| w.3 == gen);
                let (name, shown) = eos::wheel_label(&label);
                if name.is_empty() {
                    self.wheels.remove(&index);
                } else {
                    self.wheels.insert(index, (name, shown, value, gen));
                }
                self.publish_wheels();
                self.names_log_due.get_or_insert(now + NAMES_LOG_AFTER);
                if self.pad_mode == "attrs" {
                    self.draw_mode();
                }
                if before != self.has_selection() {
                    self.refresh_rings();
                }
            }
            EosEvent::Locked(on) => self.eos_lock_event(on, now),
            EosEvent::Softkey { index, label } => {
                debug!("Eos softkey {index}: {label:?}");
                if label.is_empty() {
                    self.softkeys.remove(&index);
                } else {
                    self.softkeys.insert(index, label);
                }
                self.names_log_due.get_or_insert(now + NAMES_LOG_AFTER);
                if self.pad_mode == "attrs" {
                    self.draw_mode();
                }
            }
            EosEvent::ShowName(name) => lock(&self.status).show_name = name,
            EosEvent::Users(users, raw) => {
                if lock(&self.status).users != users {
                    self.log(LogKind::Info, format!("Eos user list: {raw}"));
                    lock(&self.status).users = users;
                }
            }
            EosEvent::CmdLine(text) => lock(&self.status).cmd_line = text,
            EosEvent::CueText { pending, text } => {
                let cue = eos::parse_cue_text(&text);
                let mut st = lock(&self.status);
                if pending {
                    st.cue_pending = cue;
                } else {
                    st.cue_active = cue;
                }
            }
            EosEvent::CueProgress(p) => lock(&self.status).cue_progress = Some(p),
            EosEvent::FaderName { .. }
            | EosEvent::PaletteCount { .. }
            | EosEvent::Palette { .. } => {
                self.mode_eos(&ev);
            }
            EosEvent::ActiveChan(text) => {
                if self.active_chan.as_deref() != Some(text.as_str()) {
                    self.active_chan = Some(text.clone());
                    self.selection_gen += 1;
                    self.selected = eos::count_channels(&text);
                    if self.selected == 0 {
                        self.wheels.clear();
                    }
                    self.selection_changed();
                    self.publish_wheels();
                }
            }
            EosEvent::SelectedCount(n) if n != self.selected => {
                if n == 0 {
                    self.wheels.clear();
                    self.publish_wheels();
                }
                self.selected = n;
                self.selection_changed();
            }
            _ => {}
        }
    }

    fn eos_fader(&mut self, n: u32, level: f32, now: Instant) {
        if self.bumps.contains_key(&n) {
            return; // our own bump echo; keep the stored level
        }
        if self
            .last_sent
            .get(&n)
            .is_some_and(|t| now.duration_since(*t) < ECHO_GUARD)
        {
            return; // echo of a move we just made
        }
        self.levels.insert(n, level);
        self.motors(n, level);
        self.refresh_strip(n);
        let tol = self.mapping.file.behaviour.pickup_tolerance;
        let mut waiting = false;
        for (i, b) in self.mapping.bindings.iter().enumerate() {
            if b.action == Action::Fader(n) && !b.motor {
                if let Some(p) = self.pickup.get_mut(&i) {
                    if p.last.is_some_and(|l| (l - level).abs() > tol) {
                        p.latched = false;
                        waiting = b.pickup;
                    }
                }
            }
        }
        self.set_fader_view(n, |v| {
            v.level = level;
            v.waiting_pickup = waiting;
        });
    }

    fn selection_changed(&mut self) {
        // Re-centre encoders and fetch real values so there's travel both ways.
        self.enc_prev.clear();
        for st in self.params.values_mut() {
            *st = ParamState::default();
        }
        self.refresh_rings();
        let mut st = lock(&self.status);
        st.selected = self.selected;
        st.params.clear();
        st.push_log(
            LogKind::Event,
            format!("Selection: {} channel(s)", self.selected),
        );
    }

    pub fn shutdown(&mut self) {
        let b = &self.mapping.file.behaviour;
        let (zero_motors, zero_eos) = (b.zero_motors_on_exit, b.zero_eos_faders_on_exit);
        if zero_motors {
            let motors: Vec<String> = self
                .mapping
                .bindings
                .iter()
                .filter(|b| b.motor)
                .map(|b| b.control.clone())
                .collect();
            for c in motors {
                let bottom = self.mapping.file.to_surface(&c, 0.0);
                self.feedback(&c, bottom);
            }
        }
        self.midi_out.extend(self.device.shutdown_messages());
        if zero_eos {
            let (bank, count) = (self.bank(), self.mapping.file.fader_bank.count);
            for n in 1..=count {
                self.osc(cmd::set_fader(bank, n, 0.0));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Running it
// ---------------------------------------------------------------------------

/// Colours for the pads of virtual fader `n` at `level`: lit up to the level,
/// the top lit pad in its active colour (default red), the rest in its colour
/// (default blue), unlit pads off. Same look as the Node Launchpad bridge.
pub fn strip_colours(mapping: &Mapping, n: u32, level: f32) -> Vec<(String, u8)> {
    let pads: Vec<(&str, f32, Option<u8>, Option<u8>)> = mapping
        .bindings
        .iter()
        .filter_map(|b| match b.action {
            Action::FaderStep { fader, step, steps } if fader == n => Some((
                b.control.as_str(),
                Action::step_levels(step, steps).1,
                b.color,
                b.color_active,
            )),
            _ => None,
        })
        .collect();
    // Light as many pads as the level is nearest to (at least one above 0), so
    // every change Eos makes shows, not only those that pass a pad's exact level.
    let steps = mapping
        .bindings
        .iter()
        .filter_map(|b| match b.action {
            Action::FaderStep { fader, steps, .. } if fader == n => Some(steps),
            _ => None,
        })
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let lit = if level <= 0.0 {
        0.0
    } else {
        (level * steps).round().max(1.0) / steps
    };
    let on = |at: f32| lit > 0.0 && at <= lit + 0.004;
    let top = pads
        .iter()
        .filter(|p| on(p.1))
        .map(|p| p.1)
        .fold(f32::MIN, f32::max);
    pads.into_iter()
        .map(|(control, at, color, active)| {
            let v = if !on(at) {
                0
            } else if at == top {
                active.unwrap_or(palette::RED)
            } else {
                color.unwrap_or(palette::BLUE)
            };
            (control.to_string(), v)
        })
        .collect()
}

#[allow(clippy::large_enum_variant)]
pub enum Command {
    Stop,
    ReloadMapping(Mapping),
    /// A control used from the screen (e.g. a pad clicked in the Live view).
    Control(ControlEvent),
    /// Lock or unlock the surface from the app.
    SetLock(bool),
    /// Act as another Eos user (selection and command line follow that user).
    SetUser(u32),
    /// A control on the programming surface used from the screen.
    ProgControl(ControlEvent),
}

/// A second surface that runs as a programming keypad beside the main one.
#[derive(Clone)]
pub struct ProgConfig {
    pub device: &'static str,
    pub midi_in: String,
    pub midi_out: String,
    pub mapping: Mapping,
    /// Its own status (pads, screen, lights) for the app to show.
    pub status: Shared,
}

#[derive(Clone)]
pub struct BridgeConfig {
    pub device: &'static str,
    pub midi_in: String,
    pub midi_out: String,
    pub eos: EosConfig,
    pub mapping: Mapping,
    pub prog: Option<ProgConfig>,
}

pub struct BridgeHandle {
    cmd: mpsc::UnboundedSender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl BridgeHandle {
    pub fn send(&self, c: Command) {
        let _ = self.cmd.send(c);
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Stop and wait for the safe-shutdown sequence to finish.
    pub fn stop(&mut self) {
        let _ = self.cmd.send(Command::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for BridgeHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub type Repaint = Arc<dyn Fn() + Send + Sync>;

pub fn start(cfg: BridgeConfig, status: Shared, repaint: Repaint) -> BridgeHandle {
    let (tx, rx) = mpsc::unbounded_channel();
    let thread = std::thread::Builder::new()
        .name("bridge".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    lock(&status).error = Some(format!("runtime: {e}"));
                    return;
                }
            };
            let result = rt.block_on(run(cfg, status.clone(), rx, repaint.clone()));
            let mut st = lock(&status);
            st.running = false;
            if let Err(e) = result {
                let msg = format!("{e:#}");
                st.push_log(LogKind::Error, msg.clone());
                st.error = Some(msg);
            } else {
                st.push_log(LogKind::Info, "Bridge stopped");
            }
            drop(st);
            repaint();
        })
        .expect("spawn bridge thread");
    BridgeHandle {
        cmd: tx,
        thread: Some(thread),
    }
}

async fn sleep_until_opt(t: Option<Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(t.into()).await,
        None => std::future::pending().await,
    }
}

async fn quit_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn run(
    cfg: BridgeConfig,
    status: Shared,
    mut cmd_rx: mpsc::UnboundedReceiver<Command>,
    repaint: Repaint,
) -> Result<()> {
    let info: DeviceInfo = crate::devices::find(cfg.device)
        .ok_or_else(|| anyhow::anyhow!("unknown device {}", cfg.device))?;
    {
        let mut st = lock(&status);
        st.error = None;
        st.device_name = info.name.to_string();
        st.midi_in = cfg.midi_in.clone();
        st.midi_out = cfg.midi_out.clone();
        st.eos_target = match cfg.eos.transport {
            crate::mapping::Transport::Udp => format!("{}:{}", cfg.eos.host, cfg.eos.send_port),
            _ => format!("{}:{} (TCP)", cfg.eos.host, cfg.eos.tcp_port),
        };
        st.eos_last_rx = None;
        // Nothing left over from another surface (a Fire's screen, its lights).
        st.screen.clear();
        st.lights.clear();
        st.surface.clear();
        st.surface_rgb.clear();
        st.pad_labels.clear();
        st.pad_mode.clear();
        st.locked = false;
        st.activity.clear();
        st.last_control = None;
        st.push_log(
            LogKind::Info,
            format!("Starting {} on {}", info.name, cfg.midi_in),
        );
    }

    let (midi_tx, mut midi_rx) = mpsc::unbounded_channel();
    let mut ports = midi::Ports::open(&cfg.midi_in, &cfg.midi_out, midi_tx)?;
    lock(&status).surface_lost = false;
    let (eos, mut eos_rx) = EosClient::connect(&cfg.eos).await?;
    lock(&status).push_log(LogKind::Info, eos.describe().to_string());

    let poll_every = Duration::from_millis(cfg.mapping.file.behaviour.selection_poll_ms.max(250));
    let mut core = Core::new((info.build)(), cfg.mapping, status.clone());
    core.eos_user = cfg.eos.user;
    lock(&status).eos_user = cfg.eos.user;
    core.startup();
    lock(&status).running = true;

    // The programming surface, if there is one. If it can't start, the main
    // surface carries on without it.
    // If it isn't plugged in yet, it joins as soon as it is.
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel();
    let mut prog_wait: Option<ProgConfig> = None;
    let mut prog: Option<Prog> = match cfg.prog {
        Some(p) => match Prog::open(&p, prog_tx.clone(), cfg.eos.user) {
            Ok(p) => {
                lock(&status).push_log(
                    LogKind::Info,
                    format!("Programming surface: {} on {}", p.name, p.ports.midi_in),
                );
                Some(p)
            }
            Err(e) => {
                lock(&status).push_log(
                    LogKind::Warn,
                    format!("Programming surface not started yet ({e:#}); it joins once it's plugged in"),
                );
                prog_wait = Some(p);
                None
            }
        },
        None => None,
    };
    let mut locks = (
        core.is_locked(),
        prog.as_ref().is_some_and(|p| p.core.is_locked()),
    );

    let mut poll = tokio::time::interval(poll_every);
    // Watch for surfaces being unplugged and plugged in again.
    let mut midi_check = tokio::time::interval(MIDI_CHECK_EVERY);
    let mut ping = tokio::time::interval(EOS_PING_EVERY);
    let quit = quit_signal();
    tokio::pin!(quit);

    loop {
        if let Some(p) = prog.as_mut() {
            sync_locks(&mut core, &mut p.core, &mut locks);
            flush(&mut p.core, &mut p.ports, &eos, &status).await;
            p.forward_log(&status);
        }
        flush(&mut core, &mut ports, &eos, &status).await;
        repaint();
        let due = [
            core.next_due(),
            prog.as_ref().and_then(|p| p.core.next_due()),
        ]
        .into_iter()
        .flatten()
        .min();
        tokio::select! {
            c = cmd_rx.recv() => match c {
                None | Some(Command::Stop) => break,
                Some(Command::ReloadMapping(m)) => core.set_mapping(m),
                Some(Command::Control(ev)) => core.on_control(ev, Instant::now()),
                Some(Command::ProgControl(ev)) => {
                    if let Some(p) = prog.as_mut() {
                        p.core.on_control(ev, Instant::now());
                    }
                }
                Some(Command::SetLock(on)) => core.set_locked(on, Instant::now()),
                Some(Command::SetUser(u)) => {
                    eos.set_user(u);
                    core.set_user(u);
                    if let Some(p) = prog.as_mut() {
                        p.core.set_user(u);
                    }
                }
            },
            Some(bytes) = midi_rx.recv() => {
                // Take the whole burst a fader move produces before sending, so
                // only the latest position goes to Eos instead of a queue of old ones.
                core.on_midi(&bytes, Instant::now());
                while let Ok(b) = midi_rx.try_recv() {
                    core.on_midi(&b, Instant::now());
                }
            }
            Some(bytes) = prog_rx.recv() => {
                if let Some(p) = prog.as_mut() {
                    p.core.on_midi(&bytes, Instant::now());
                    while let Ok(b) = prog_rx.try_recv() {
                        p.core.on_midi(&b, Instant::now());
                    }
                }
            }
            Some(ev) = eos_rx.recv() => {
                let mut evs = vec![ev];
                while let Ok(e) = eos_rx.try_recv() {
                    evs.push(e);
                }
                if let Some(p) = prog.as_mut() {
                    for e in &evs {
                        p.core.on_eos(e.clone(), Instant::now());
                    }
                }
                for e in evs {
                    core.on_eos(e, Instant::now());
                }
            }
            _ = poll.tick() => core.poll(),
            _ = midi_check.tick() => {
                let now = Instant::now();
                link_changed(&mut core, ports.check(), info.name, &status, now);
                if let Some(p) = prog.as_mut() {
                    link_changed(&mut p.core, p.ports.check(), p.name, &status, now);
                } else if let Some(p) = &prog_wait {
                    // The programming surface has been plugged in: start it.
                    let present = midi::find_port(&midi::input_names(), &p.midi_in).is_some();
                    if present {
                        if let Ok(mut started) = Prog::open(p, prog_tx.clone(), core.eos_user) {
                            lock(&status).push_log(
                                LogKind::Info,
                                format!("Programming surface {} connected", started.name),
                            );
                            // It catches up with what Eos is doing on the next update;
                            // ask for the basics now.
                            started.core.poll();
                            locks.1 = started.core.is_locked();
                            if core.is_locked() {
                                started.core.mirror_lock(true, now);
                            }
                            prog = Some(started);
                            prog_wait = None;
                        }
                    }
                }
            }
            _ = ping.tick() => core.ping(),
            _ = sleep_until_opt(due) => {
                core.tick(Instant::now());
                if let Some(p) = prog.as_mut() {
                    p.core.tick(Instant::now());
                }
            }
            _ = &mut quit => {
                lock(&status).quit_requested = true;
                break;
            }
        }
    }

    lock(&status).push_log(LogKind::Info, "Shutting down safely...");
    if let Some(p) = prog.as_mut() {
        p.core.shutdown();
        flush(&mut p.core, &mut p.ports, &eos, &status).await;
        lock(&p.core.status).running = false;
    }
    core.shutdown();
    flush(&mut core, &mut ports, &eos, &status).await;
    // Give the last UDP packets and MIDI messages time to leave.
    tokio::time::sleep(Duration::from_millis(150)).await;
    Ok(())
}

/// The programming surface's core and MIDI ports.
struct Prog {
    core: Core,
    ports: midi::Ports,
    name: &'static str,
}

impl Prog {
    fn open(cfg: &ProgConfig, tx: mpsc::UnboundedSender<Vec<u8>>, user: u32) -> Result<Prog> {
        let info = crate::devices::find(cfg.device)
            .ok_or_else(|| anyhow::anyhow!("unknown device {}", cfg.device))?;
        let ports = midi::Ports::open(&cfg.midi_in, &cfg.midi_out, tx)?;
        {
            let mut st = lock(&cfg.status);
            *st = Status::default();
            st.device_name = info.name.to_string();
            st.midi_in = cfg.midi_in.clone();
            st.midi_out = cfg.midi_out.clone();
            st.eos_user = user;
            st.quiet = true;
        }
        let mut core = Core::new((info.build)(), cfg.mapping.clone(), cfg.status.clone());
        core.prog_only = true;
        core.eos_user = user;
        core.startup();
        lock(&cfg.status).running = true;
        Ok(Prog {
            core,
            ports,
            name: info.name,
        })
    }

    /// Show the programming surface's log lines in the main log.
    fn forward_log(&mut self, main: &Shared) {
        let lines: Vec<LogLine> = lock(&self.core.status).log.drain(..).collect();
        if lines.is_empty() {
            return;
        }
        let mut st = lock(main);
        for l in lines {
            // Eos chatter (console lock, user list...) is already in the main
            // log once; the surface's own lock is worth seeing.
            if l.text.starts_with("Console") || l.text.starts_with("Eos ") {
                continue;
            }
            if matches!(l.kind, LogKind::Event | LogKind::Warn | LogKind::Error)
                || l.text.contains("locked")
            {
                st.push_log(l.kind, format!("{}: {}", self.name, l.text));
            }
        }
    }
}

/// Two surfaces lock and unlock together: whichever changed, the other follows.
fn sync_locks(main: &mut Core, prog: &mut Core, last: &mut (bool, bool)) {
    let now = Instant::now();
    let (a, b) = (main.is_locked(), prog.is_locked());
    if a != last.0 && b != a {
        prog.mirror_lock(a, now);
    } else if b != last.1 && a != b {
        main.mirror_lock(b, now);
    }
    *last = (main.is_locked(), prog.is_locked());
}

/// Drop superseded fader levels and motor positions: when several are queued for
/// the same fader, only the newest matters. Everything else keeps its order.
fn coalesce(core: &mut Core) {
    let mut seen = std::collections::HashSet::new();
    let mut osc: Vec<OscMessage> = core
        .osc_out
        .drain(..)
        .rev()
        .filter(|m| !is_fader_level(&m.addr) || seen.insert(m.addr.clone()))
        .collect();
    osc.reverse();
    core.osc_out = osc;

    let mut seen = std::collections::HashSet::new();
    let mut midi: Vec<Vec<u8>> = core
        .midi_out
        .drain(..)
        .rev()
        .filter(|b| !(b.len() == 3 && b[0] & 0xF0 == 0xB0) || seen.insert((b[0], b[1])))
        .collect();
    midi.reverse();
    core.midi_out = midi;
}

/// `/eos/fader/<bank>/<n>` (a level), not `/page/..` or `/config/..`.
fn is_fader_level(addr: &str) -> bool {
    addr.strip_prefix("/eos/fader/")
        .map(|r| {
            let mut parts = r.split('/');
            matches!((parts.next(), parts.next(), parts.next()), (Some(b), Some(i), None) if b.parse::<u32>().is_ok() && i.parse::<u32>().is_ok())
        })
        .unwrap_or(false)
}

/// A surface went away or came back: say so, and set it up again once back.
fn link_changed(core: &mut Core, link: midi::Link, name: &str, status: &Shared, now: Instant) {
    match link {
        midi::Link::Same => return,
        midi::Link::Lost => {
            lock(status).push_log(
                LogKind::Warn,
                format!("{name} disconnected: waiting for it to come back"),
            );
        }
        midi::Link::Back => {
            lock(status).push_log(LogKind::Info, format!("{name} reconnected"));
            core.surface_back(now);
        }
    }
    lock(&core.status).surface_lost = link == midi::Link::Lost;
}

async fn flush(core: &mut Core, out: &mut midi::Ports, eos: &EosClient, status: &Shared) {
    coalesce(core);
    let n = core.osc_out.len() as u64;
    for m in core.osc_out.drain(..) {
        eos.send_msg(m).await;
    }
    // While the surface is unplugged there's nowhere to send; it's set up
    // from scratch when it's back.
    for b in core.midi_out.drain(..) {
        if !out.send(&b) {
            break;
        }
    }
    core.midi_out.clear();
    if n > 0 {
        lock(status).osc_tx += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::xtouch_compact;
    use crate::mapping::Mapping;
    use rosc::OscType;

    fn core() -> Core {
        let dev = xtouch_compact::build();
        let file = Mapping::parse(include_str!("../mappings/xtouch-compact.eosmap")).unwrap();
        let m = Mapping::resolve(file, &dev).unwrap();
        Core::new(Box::new(dev), m, Arc::new(Mutex::new(Status::default())))
    }

    fn addrs(c: &mut Core) -> Vec<String> {
        c.osc_out.drain(..).map(|m| m.addr).collect()
    }

    #[test]
    fn startup_subscribes_and_configures_bank() {
        let mut c = core();
        c.startup();
        let a = addrs(&mut c);
        assert!(a.contains(&"/eos/subscribe".to_string()));
        assert!(a.contains(&"/eos/fader/1/config/10".to_string()));
        // GO LED + page ring
        assert!(c.midi_out.contains(&vec![0xB0, 64, 127]));
        assert!(c.midi_out.contains(&vec![0xB0, 22, 0]));
    }

    #[test]
    fn fader_moves_and_motor_follows_eos() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_midi(&[0xB0, 3, 127], t0);
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/3");
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(1.0)]);
        c.osc_out.clear();

        // Echo within the guard window is ignored (no motor fight).
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 3,
                level: 0.2,
            },
            t0 + Duration::from_millis(50),
        );
        assert!(c.midi_out.is_empty());

        // A change made on the console later moves the motor.
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 3,
                level: 0.5,
            },
            t0 + Duration::from_secs(1),
        );
        assert_eq!(c.midi_out, vec![vec![0xB0, 3, 64]]);

        // Fader 10 lives on CC 23.
        c.midi_out.clear();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 10,
                level: 1.0,
            },
            t0 + Duration::from_secs(1),
        );
        assert_eq!(c.midi_out, vec![vec![0xB0, 23, 127]]);
    }

    #[test]
    fn bump_restores_previous_level_even_after_echo() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 2,
                level: 0.4,
            },
            t0,
        );
        c.midi_out.clear();
        c.on_midi(&[0x90, 41, 127], t0); // bump 2 on
        assert_eq!(c.osc_out.last().unwrap().args, vec![OscType::Float(1.0)]);
        // Eos echoes full while held: must not overwrite the stored level.
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 2,
                level: 1.0,
            },
            t0 + Duration::from_secs(1),
        );
        c.osc_out.clear();
        c.on_midi(&[0x80, 41, 0], t0 + Duration::from_secs(2)); // release
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/2");
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(0.4)]);
        assert_eq!(c.midi_out.last().unwrap(), &vec![0xB0, 2, 51]);
    }

    #[test]
    fn motor_movement_is_not_sent_back_to_eos() {
        let mut c = core();
        let t0 = Instant::now();
        // Eos puts fader 9 at full; the motor drives up but stops short and hunts.
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 9,
                level: 1.0,
            },
            t0,
        );
        c.osc_out.clear();
        for (ms, v) in [
            (50u64, 40u8),
            (200, 110),
            (400, 121),
            (900, 122),
            (1500, 120),
            (3000, 121),
        ] {
            c.on_midi(&[0xB0, 9, v], t0 + Duration::from_millis(ms));
        }
        assert!(
            c.osc_out.is_empty(),
            "motor travel leaked to Eos: {:?}",
            c.osc_out
        );
        // Someone pulls it down: that does go to Eos.
        c.on_midi(&[0xB0, 9, 90], t0 + Duration::from_millis(4000));
        c.on_midi(&[0xB0, 9, 80], t0 + Duration::from_millis(4050));
        assert_eq!(c.osc_out.len(), 2);
        assert_eq!(c.osc_out[1].addr, "/eos/fader/1/9");
    }

    #[test]
    fn calibrated_travel() {
        let mut c = core();
        c.mapping.file.travel.insert("fader.9".into(), [10, 116]);
        let t0 = Instant::now();
        // Motor kept just inside the calibrated ends.
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 9,
                level: 1.0,
            },
            t0,
        );
        assert_eq!(c.midi_out.last().unwrap(), &vec![0xB0, 9, 114]);
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 9,
                level: 0.0,
            },
            t0,
        );
        assert_eq!(c.midi_out.last().unwrap(), &vec![0xB0, 9, 12]);
        // Other faders keep the full range.
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 8,
                level: 1.0,
            },
            t0,
        );
        assert_eq!(c.midi_out.last().unwrap(), &vec![0xB0, 8, 127]);
        // Fader 9 at its physical top/bottom reads as 100% / 0% in Eos.
        c.motor_targets.clear();
        c.osc_out.clear();
        c.on_midi(&[0xB0, 9, 116], t0);
        c.on_midi(&[0xB0, 9, 10], t0 + Duration::from_millis(10));
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(1.0)]);
        assert_eq!(c.osc_out[1].args, vec![OscType::Float(0.0)]);
    }

    #[test]
    fn bump_release_ignores_motor_travel() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 4,
                level: 0.3,
            },
            t0,
        );
        c.on_midi(&[0x90, 43, 127], t0); // bump 4
        c.on_midi(&[0xB0, 4, 120], t0 + Duration::from_millis(300)); // motor heading to full
        c.osc_out.clear();
        c.on_midi(&[0x80, 43, 0], t0 + Duration::from_millis(500));
        assert_eq!(
            c.osc_out[0].args,
            vec![OscType::Float(0.3)],
            "restores the real level, not motor position"
        );
    }

    #[test]
    fn note_13_bumps_fader_10() {
        let mut c = core();
        c.on_midi(&[0x90, 13, 127], Instant::now());
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/10");
    }

    #[test]
    fn go_stop_and_paging() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_midi(&[0x90, 54, 127], t0);
        c.on_midi(&[0x90, 53, 127], t0);
        c.on_midi(&[0x90, 50, 127], t0);
        c.on_midi(&[0x90, 49, 127], t0);
        c.on_midi(&[0x90, 49, 127], t0);
        assert_eq!(
            addrs(&mut c),
            vec![
                "/eos/key/go_0",
                "/eos/key/stop",
                "/eos/fader/1/page/1",
                "/eos/fader/1/page/-1",
                "/eos/fader/1/page/-1"
            ]
        );
        assert_eq!(c.page, 1, "page never goes below 1");
        assert_eq!(c.midi_out.last().unwrap(), &vec![0xB0, 22, 0]);
        assert!(c.page_sync_due.is_some());
    }

    fn wheel(c: &mut Core, addr: &str) -> Vec<f32> {
        c.osc_out
            .iter()
            .filter(|m| m.addr == addr)
            .map(|m| match m.args[0] {
                OscType::Int(n) => n as f32,
                _ => panic!("wheel ticks must be Int"),
            })
            .collect()
    }

    fn eos_wheel(c: &mut Core, index: u32, label: &str) {
        c.on_eos(
            EosEvent::Wheel {
                index,
                label: label.into(),
                value: None,
            },
            Instant::now(),
        );
    }

    #[test]
    fn layer_b_faders_follow_the_selection() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_eos(EosEvent::ActiveChan("101 [80] Spot".into()), t0);
        eos_wheel(&mut c, 1, "Intens  [80]");
        eos_wheel(&mut c, 2, "Red  [25]");
        assert!(c.midi_out.contains(&vec![0xB0, 28, 102])); // B1 intens 80%
        assert!(c.midi_out.contains(&vec![0xB0, 29, 32])); // B2 red 25%
                                                           // Nothing selected: they drop to the bottom.
        c.midi_out.clear();
        c.on_eos(EosEvent::ActiveChan(String::new()), t0);
        assert!(c.midi_out.contains(&vec![0xB0, 28, 0]));
        assert!(c.midi_out.contains(&vec![0xB0, 29, 0]));
    }

    #[test]
    fn faders_catch_up_after_a_layer_switch() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 2,
                level: 1.0,
            },
            t0,
        );
        // On layer B, Eos moves fader 2; the surface ignores it there.
        c.on_midi(&[0xB0, 111, 127], t0);
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 2,
                level: 0.5,
            },
            t0,
        );
        c.midi_out.clear();
        // Back on layer A: the first layer A control puts fader 2 at 50%.
        c.on_midi(&[0xB0, 101, 127], t0 + Duration::from_secs(3));
        assert!(c.midi_out.contains(&vec![0xB0, 2, 64]), "{:?}", c.midi_out);
        // A program change (layer button) does the same.
        c.midi_out.clear();
        c.on_midi(&[0xC0, 0], t0 + Duration::from_secs(4));
        assert!(c.midi_out.contains(&vec![0xB0, 2, 64]));
    }

    fn launchpad() -> Core {
        let dev = crate::devices::launchpad::build(crate::devices::launchpad::Model::Mk2);
        let file = Mapping::parse(include_str!("../mappings/launchpad.eosmap")).unwrap();
        let m = Mapping::resolve(file, &dev).unwrap();
        Core::new(Box::new(dev), m, Arc::new(Mutex::new(Status::default())))
    }

    fn fire() -> Core {
        let dev = crate::devices::akai_fire::Fire::new();
        let file = Mapping::parse(include_str!("../mappings/akai-fire.eosmap")).unwrap();
        let m = Mapping::resolve(file, &dev).unwrap();
        Core::new(Box::new(dev), m, Arc::new(Mutex::new(Status::default())))
    }

    #[test]
    fn fire_as_a_programming_surface() {
        let mut c = fire();
        c.prog_only = true;
        let t0 = Instant::now();
        c.startup();
        assert_eq!(c.pad_mode, "keypad", "starts on the keypad");
        assert!(
            !addrs(&mut c).iter().any(|a| a.contains("/config/")),
            "leaves the fader bank to the main surface"
        );
        // BANK would leave the keypad; here it stays.
        c.on_midi(&[0x90, 26, 127], t0);
        c.on_midi(&[0x80, 26, 0], t0);
        assert_eq!(c.pad_mode, "keypad");
        // Pattern up (fader page) does nothing; Play is still GO.
        c.osc_out.clear();
        c.on_midi(&[0x90, 31, 127], t0);
        c.on_midi(&[0x80, 31, 0], t0);
        assert!(c.osc_out.is_empty(), "no fader page change");
        c.on_midi(&[0x90, 51, 127], t0);
        assert!(addrs(&mut c).contains(&"/eos/key/go_0".to_string()));
    }

    #[test]
    fn two_surfaces_lock_together() {
        let mut main = core();
        let mut prog = fire();
        prog.prog_only = true;
        main.startup();
        prog.startup();
        let mut last = (false, false);
        main.set_locked(true, Instant::now());
        sync_locks(&mut main, &mut prog, &mut last);
        assert!(prog.is_locked(), "the keypad locks with the main surface");
        prog.osc_out.clear();
        // Unlock from the keypad surface: the main one follows, and only one
        // console lockout toggle goes to Eos.
        prog.set_locked(false, Instant::now());
        sync_locks(&mut main, &mut prog, &mut last);
        assert!(!main.is_locked());
        assert_eq!(
            prog.pad_mode, "keypad",
            "back on the keypad after unlocking"
        );
        let toggles = main
            .osc_out
            .iter()
            .chain(prog.osc_out.iter())
            .filter(|m| m.addr == "/eos/key/console_lockout")
            .count();
        assert_eq!(toggles, 2, "one to lock the console, one to unlock it");
    }

    #[test]
    fn akai_fire_default_mapping() {
        let mut c = fire();
        let t0 = Instant::now();
        c.startup();
        assert!(c.midi_out.iter().any(|m| m == &vec![0xB0, 0x7F, 0x00]));
        c.osc_out.clear();
        // Column 3: top pad (row 4 = note 56) -> fader 3 at 100%.
        c.on_midi(&[0x90, 56, 100], t0);
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/3");
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(1.0)]);
        // Column 3, bottom pad (row 1 = note 104) -> 0%; row 2 (note 88) -> 50%.
        c.osc_out.clear();
        c.on_midi(&[0x90, 104, 100], t0 + Duration::from_secs(1));
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(0.0)]);
        c.osc_out.clear();
        c.on_midi(&[0x90, 88, 100], t0 + Duration::from_secs(2));
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/3");
        match c.osc_out[0].args[0] {
            OscType::Float(v) => assert!((v - 0.5).abs() < 0.01, "{v}"),
            ref a => panic!("{a:?}"),
        }
        // Bumps are on the grey pads: top row, column 12 (note 65) = bump 2,
        // second row, column 11 (note 80) = bump 6.
        c.osc_out.clear();
        c.on_midi(&[0x90, 65, 100], t0 + Duration::from_secs(3));
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/2");
        c.on_midi(&[0x80, 65, 0], t0 + Duration::from_secs(3));
        c.osc_out.clear();
        c.on_midi(&[0x90, 80, 100], t0 + Duration::from_secs(3));
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/6");
        c.on_midi(&[0x80, 80, 0], t0 + Duration::from_secs(3));
        // Corner pads of the grey block are macros.
        c.osc_out.clear();
        c.on_midi(&[0x90, 69, 100], t0 + Duration::from_secs(4));
        assert!(
            addrs(&mut c).iter().any(|a| a.contains("macro")),
            "pad.4.16 = macro 13"
        );
        // Knob 2 (pan) turns the pan wheel; the Select knob pages.
        c.osc_out.clear();
        c.on_midi(&[0xB0, 17, 2], t0);
        assert_eq!(c.osc_out[0].addr, "/eos/wheel/coarse/pan");
        c.osc_out.clear();
        c.on_midi(&[0xB0, 118, 0x7F], t0);
        assert!(
            addrs(&mut c)[0].contains("/eos/fader/1/page/-1"),
            "page down"
        );
        // PLAY = GO, and its LED goes bright while held.
        c.midi_out.clear();
        c.on_midi(&[0x90, 51, 127], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/go_0"]);
        assert!(c.midi_out.contains(&vec![0xB0, 51, 4]));
        // Spare buttons are console keys.
        for (note, key) in [
            (53, "record"),
            (50, "update"),
            (33, "clear_cmd"),
            (25, "enter"),
            (36, "highlight"),
            (37, "rem_dim"),
            (38, "home"),
            (39, "sneak"),
        ] {
            c.on_midi(&[0x90, note, 127], t0);
            assert_eq!(
                addrs(&mut c),
                vec![format!("/eos/key/{key}")],
                "note {note}"
            );
            c.on_midi(&[0x80, note, 0], t0);
            c.osc_out.clear();
        }
        // Strip pads light over SysEx.
        c.midi_out.clear();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 5,
                level: 0.7,
            },
            t0 + Duration::from_secs(5),
        );
        assert!(c.midi_out.iter().any(|m| m[0] == 0xF0 && m[1] == 0x47));
    }

    #[test]
    fn fire_screen_follows_the_show() {
        let oled = |c: &Core| {
            c.midi_out
                .iter()
                .filter(|m| m.starts_with(&[0xF0, 0x47, 0x7F, 0x43, 0x0E]))
                .count()
        };
        let mut c = fire();
        let t0 = Instant::now();
        c.startup();
        assert_eq!(oled(&c), 1, "screen drawn at startup");
        let first = lock(&c.status).screen.clone();
        assert_eq!(first.len(), crate::screen::W * crate::screen::H);
        // A new cue redraws once things settle, and only then.
        c.midi_out.clear();
        c.on_eos(
            EosEvent::CueText {
                pending: false,
                text: "1/5 Opening Look 3.0 100%".into(),
            },
            t0,
        );
        c.tick(t0 + Duration::from_millis(10));
        assert_eq!(oled(&c), 0, "waits for a burst to settle");
        c.tick(t0 + Duration::from_millis(100));
        assert_eq!(oled(&c), 1);
        assert_ne!(lock(&c.status).screen, first);
        // Nothing new: the idle refresh doesn't resend the same picture straight
        // away, but does every couple of seconds to keep the screen awake.
        c.midi_out.clear();
        c.tick(t0 + Duration::from_millis(1100));
        assert_eq!(oled(&c), 0);
        c.tick(t0 + Duration::from_millis(2200));
        assert_eq!(oled(&c), 1, "keep-alive");
        // Touching a knob shows its value; letting go clears it after a moment.
        let before = lock(&c.status).screen.clone();
        c.on_midi(&[0x90, 17, 127], t0 + Duration::from_secs(3));
        c.tick(t0 + Duration::from_millis(3100));
        assert_ne!(lock(&c.status).screen, before, "knob overlay");
        c.on_midi(&[0x80, 17, 0], t0 + Duration::from_secs(4));
        c.tick(t0 + Duration::from_millis(4100));
        assert!(c.knob_shown.is_some(), "lingers");
        let due = c.next_due().unwrap();
        assert!(due <= t0 + Duration::from_millis(4000) + status_screen::KNOB_LINGER);
        c.tick(t0 + Duration::from_secs(6));
        assert!(c.knob_shown.is_none());
        assert_eq!(lock(&c.status).screen, before);
    }

    #[test]
    fn switching_eos_user() {
        let mut c = core();
        c.on_eos(
            EosEvent::Users(
                vec![eos::EosUser {
                    id: 3,
                    kind: "ETCnomad".into(),
                    name: "Laptop".into(),
                }],
                String::new(),
            ),
            Instant::now(),
        );
        assert_eq!(
            lock(&c.status).users[0].title(None),
            "User 3: Laptop (ETCnomad)"
        );
        assert_eq!(
            lock(&c.status).users[0].title(Some("Scott M | LogicProductions")),
            "User 3: Scott M | LogicProductions"
        );
        assert_eq!(lock(&c.status).users[0].id, 3);
        c.osc_out.clear();
        c.set_user(3);
        assert_eq!(addrs(&mut c), vec!["/eos/user", "/eos/get/chans"]);
        assert_eq!(lock(&c.status).eos_user, 3);
        c.set_user(3);
        assert!(c.osc_out.is_empty(), "no change, nothing sent");
    }

    #[test]
    fn fire_locked_screen_scrolls_long_show_names() {
        let mut c = fire();
        let t0 = Instant::now();
        c.startup();
        c.on_eos(EosEvent::ShowName("A Midsummer Night's Dream".into()), t0);
        c.set_locked(true, t0);
        c.tick(t0 + Duration::from_millis(100));
        let a = lock(&c.status).screen.clone();
        let due = c.next_due().unwrap();
        assert!(due <= t0 + Duration::from_millis(200), "next frame soon");
        c.tick(t0 + Duration::from_millis(400));
        assert_ne!(lock(&c.status).screen, a, "scrolled");
        // A short name sits still: no fast redraws.
        c.on_eos(
            EosEvent::ShowName("Hair".into()),
            t0 + Duration::from_millis(500),
        );
        c.tick(t0 + Duration::from_millis(600));
        assert!(c.screen_due.unwrap() >= t0 + Duration::from_millis(1500));
    }

    #[test]
    fn fire_bank_shows_the_programming_keypad() {
        let mut c = fire();
        let t0 = Instant::now();
        c.startup();
        assert!(
            c.midi_out.contains(&vec![0xB0, 0x1B, 1]),
            "Mixer light: faders"
        );
        c.midi_out.clear();
        c.osc_out.clear();
        c.on_midi(&[0x90, 26, 127], t0);
        c.on_midi(&[0x80, 26, 0], t0);
        assert_eq!(c.pad_mode, "keypad");
        assert!(
            c.midi_out.contains(&vec![0xB0, 0x1B, 2]),
            "User 1 light: keypad"
        );
        // Number pad on the left: top-left pad (note 54) is 7, bottom row
        // column 4 (note 105) is Enter.
        c.osc_out.clear();
        c.on_midi(&[0x90, 54, 100], t0);
        c.on_midi(&[0x80, 54, 0], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/7"]);
        c.on_midi(&[0x90, 105, 100], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/enter"]);
        // On the right: column 11 (note 64) is 7; column 2 is a spacer, dark.
        c.mapping.file.keypad.side = crate::mapping::KeypadSide::Right;
        c.on_midi(&[0x90, 64, 100], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/7"]);
        c.on_midi(&[0x90, 55, 100], t0);
        assert!(addrs(&mut c).is_empty());
        // Grey-block pads that used to be bumps are keypad keys or dark.
        c.on_midi(&[0x90, 65, 100], t0);
        assert!(!addrs(&mut c).iter().any(|a| a.starts_with("/eos/fader")));
        // BANK again: back to the faders.
        c.on_midi(&[0x90, 26, 127], t0);
        assert_eq!(c.pad_mode, "");
        c.on_midi(&[0x90, 54, 100], t0);
        assert_eq!(addrs(&mut c)[0], "/eos/fader/1/1");
    }

    #[test]
    fn launchpad_keypad_lights_the_chord_and_darkens_other_modes() {
        let mut c = launchpad();
        let t0 = Instant::now();
        c.startup();
        let led = |c: &Core, cc: u8| {
            c.midi_out
                .iter()
                .rev()
                .find(|m| m.len() == 3 && m[0] == 0xB0 && m[1] == cc)
                .map(|m| m[2])
        };
        assert_eq!(led(&c, 110), Some(palette::lookup("cyan").unwrap()));
        c.midi_out.clear();
        c.on_midi(&[0xB0, 108, 127], t0);
        c.on_midi(&[0xB0, 109, 127], t0);
        c.on_midi(&[0xB0, 109, 0], t0);
        c.on_midi(&[0xB0, 108, 0], t0);
        assert_eq!(c.pad_mode, "keypad");
        let green = crate::mapping::KeypadCfg::DEFAULT_COLOR;
        assert_eq!((led(&c, 108), led(&c, 109)), (Some(green), Some(green)));
        assert_eq!((led(&c, 110), led(&c, 111)), (Some(0), Some(0)));
        // Top 7 and 8 do nothing on the keypad...
        c.on_midi(&[0xB0, 110, 127], t0);
        c.on_midi(&[0xB0, 110, 0], t0);
        c.on_midi(&[0xB0, 111, 127], t0);
        c.on_midi(&[0xB0, 111, 0], t0);
        assert_eq!(c.pad_mode, "keypad");
        // ...but still lock the surface with the sweep (8, 7, 6, 5).
        for cc in [111u8, 110, 109, 108] {
            c.on_midi(&[0xB0, cc, 127], t0);
            c.on_midi(&[0xB0, cc, 0], t0);
        }
        assert!(c.locked.is_some());
        // A custom colour, and keep_modes leaves them working.
        let mut c = launchpad();
        c.mapping.file.keypad.color = Some(toml::Value::String("amber".into()));
        c.mapping.file.keypad.keep_modes = true;
        c.startup();
        c.set_mode("keypad".into(), t0);
        assert_eq!(led(&c, 108), palette::lookup("amber"));
        assert_eq!(led(&c, 110), palette::lookup("cyan"));
        c.on_midi(&[0xB0, 110, 127], t0);
        assert_eq!(c.pad_mode, "bp");
    }

    #[test]
    fn launchpad_chord_toggles_the_keypad() {
        let mut c = launchpad();
        let t0 = Instant::now();
        c.startup();
        // Top 5 then top 6 while 5 is held.
        c.on_midi(&[0xB0, 108, 127], t0);
        c.on_midi(&[0xB0, 109, 127], t0);
        assert_eq!(c.pad_mode, "keypad");
        c.on_midi(&[0xB0, 109, 0], t0);
        c.on_midi(&[0xB0, 108, 0], t0);
        assert_eq!(c.pad_mode, "keypad", "releasing doesn't undo it");
        c.osc_out.clear();
        c.on_midi(&[0x90, 81, 100], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/7"]);
        // A single top 5 still toggles colour palettes as before...
        c.on_midi(&[0xB0, 108, 127], t0);
        assert_eq!(c.pad_mode, "cp");
        c.on_midi(&[0xB0, 108, 0], t0);
        c.on_midi(&[0xB0, 108, 127], t0);
        c.on_midi(&[0xB0, 108, 0], t0);
        assert_eq!(c.pad_mode, "");
        // ...and the chord from the keypad goes back to the faders.
        c.set_mode("keypad".into(), t0);
        c.on_midi(&[0xB0, 109, 127], t0);
        c.on_midi(&[0xB0, 108, 127], t0);
        assert_eq!(c.pad_mode, "");
    }

    #[test]
    fn fire_status_lights_follow_eos() {
        let mut c = fire();
        let t0 = Instant::now();
        c.startup();
        let light = |c: &Core, cc: u8| {
            c.midi_out
                .iter()
                .rev()
                .find(|m| m.len() == 3 && m[0] == 0xB0 && m[1] == cc)
                .map(|m| m[2])
        };
        // Nothing heard from Eos yet: light 1 dull red, the rest off.
        assert_eq!(light(&c, 0x28), Some(1));
        assert_eq!(light(&c, 0x2A), Some(0));
        c.midi_out.clear();
        c.on_eos(EosEvent::SelectedCount(3), t0);
        assert_eq!(light(&c, 0x28), Some(4), "Eos online: green");
        assert_eq!(light(&c, 0x2A), Some(4), "channels selected: green");
        assert_eq!(light(&c, 0x29), None, "unchanged lights aren't resent");
        c.on_eos(
            EosEvent::CueText {
                pending: true,
                text: "1/13 Storm 8.0".into(),
            },
            t0,
        );
        let first = light(&c, 0x29).unwrap();
        c.tick(t0 + Duration::from_millis(500));
        let second = light(&c, 0x29).unwrap();
        let mut seen = [first, second];
        seen.sort();
        assert_eq!(seen, [2, 4], "pending cue flashes green");
        lock(&c.status).locked = true;
        c.tick(t0 + Duration::from_millis(1000));
        assert_eq!(light(&c, 0x2B), Some(3), "locked: red");
    }

    #[test]
    fn go_flashes_while_a_cue_is_pending() {
        let mut c = fire();
        let t0 = Instant::now();
        c.startup();
        c.tick(t0);
        c.midi_out.clear();
        c.on_eos(
            EosEvent::CueText {
                pending: true,
                text: "1/13 Storm 8.0".into(),
            },
            t0,
        );
        let play = |c: &Core| {
            c.midi_out
                .iter()
                .filter(|m| m.len() == 3 && m[0] == 0xB0 && m[1] == 51)
                .map(|m| m[2])
                .collect::<Vec<_>>()
        };
        // Whatever half the shared clock starts on, it alternates.
        c.tick(t0 + Duration::from_millis(450));
        c.tick(t0 + Duration::from_millis(900));
        c.tick(t0 + Duration::from_millis(1350));
        let seen = play(&c);
        assert!(
            seen == [4, 2, 4] || seen == [2, 4, 2],
            "bright / dull green: {seen:?}"
        );
        // No pending cue: steady dull green.
        c.midi_out.clear();
        lock(&c.status).cue_pending = None;
        c.tick(t0 + Duration::from_millis(2000));
        c.tick(t0 + Duration::from_millis(2500));
        assert_eq!(play(&c), vec![2, 2]);
    }

    #[test]
    fn shift_clear_wipes_the_programmer() {
        let now = Instant::now();
        for prog in [false, true] {
            let mut c = fire();
            c.prog_only = prog;
            c.startup();
            c.set_mode("keypad".into(), now);
            let press = |c: &mut Core, control: &str, down: bool| {
                c.on_control(
                    ControlEvent {
                        control: control.into(),
                        kind: if down {
                            EventKind::Press
                        } else {
                            EventKind::Release
                        },
                    },
                    now,
                )
            };
            let sent = |c: &mut Core| c.osc_out.drain(..).map(|m| m.addr).collect::<Vec<_>>();
            for clear in ["button.browser", "pad.1.1"] {
                c.osc_out.clear();
                press(&mut c, clear, true);
                press(&mut c, clear, false);
                assert_eq!(sent(&mut c), ["/eos/key/clear_cmd"], "{clear} alone");
                press(&mut c, "button.shift", true);
                press(&mut c, clear, true);
                press(&mut c, clear, false);
                press(&mut c, "button.shift", false);
                let out: Vec<_> = c.osc_out.drain(..).collect();
                assert_eq!(out.len(), 1, "{clear} with shift (prog {prog})");
                assert_eq!(out[0].addr, "/eos/newcmd");
                assert_eq!(
                    out[0].args,
                    [OscType::String("Select_Manual Sneak#".into())]
                );
            }
        }
    }

    #[test]
    fn fire_alt_shows_attributes_and_softkeys() {
        let now = Instant::now();
        let mut c = fire();
        c.prog_only = true;
        c.startup();
        let ev = |c: &mut Core, control: &str, kind: EventKind| {
            c.on_control(
                ControlEvent {
                    control: control.into(),
                    kind,
                },
                now,
            )
        };
        let tap = |c: &mut Core, control: &str| {
            ev(c, control, EventKind::Press);
            ev(c, control, EventKind::Release);
        };
        assert_eq!(c.pad_mode, "keypad");
        for (i, name) in [
            "Intens",
            "Pan",
            "Tilt",
            "Red",
            "Green",
            "Blue",
            "Gobo Select",
            "Zoom",
        ]
        .iter()
        .enumerate()
        {
            c.on_eos(
                EosEvent::Wheel {
                    index: i as u32 + 1,
                    label: format!("{name}  [0]"),
                    value: Some(0.0),
                },
                now,
            );
        }
        c.on_eos(
            EosEvent::Softkey {
                index: 1,
                label: "Fan".into(),
            },
            now,
        );
        tap(&mut c, "button.alt");
        assert_eq!(c.pad_mode, "attrs");
        c.tick(now + Duration::from_secs(4));
        let log: Vec<String> = lock(&c.status).log.iter().map(|l| l.text.clone()).collect();
        assert!(
            log.iter()
                .any(|l| l.starts_with("Eos attributes: 1 Intens, 2 Pan, 3 Tilt")),
            "{log:?}"
        );
        assert!(log.iter().any(|l| l == "Eos softkeys: 1 Fan"), "{log:?}");
        assert_eq!(
            lock(&c.status)
                .pad_labels
                .get("pad.4.2")
                .map(String::as_str),
            Some("Pan")
        );
        assert_eq!(
            lock(&c.status)
                .pad_labels
                .get("pad.1.1")
                .map(String::as_str),
            Some("Fan")
        );
        c.osc_out.clear();
        // Knob 1 turns the first attribute; tap Tilt and knob 2 turns Red.
        ev(&mut c, "knob.1", EventKind::Turn(2));
        tap(&mut c, "pad.4.3");
        ev(&mut c, "knob.2", EventKind::Turn(-1));
        // Pattern down: on to the next group (colour), knob 1 = Red.
        tap(&mut c, "button.pattern_down");
        ev(&mut c, "knob.1", EventKind::Turn(1));
        tap(&mut c, "button.pattern_down");
        ev(&mut c, "knob.1", EventKind::Turn(1));
        tap(&mut c, "pad.1.1");
        tap(&mut c, "button.grid_right");
        let sent: Vec<String> = c.osc_out.drain(..).map(|m| m.addr).collect();
        assert_eq!(
            sent,
            [
                "/eos/active/wheel/coarse/1",
                "/eos/active/wheel/coarse/4",
                "/eos/active/wheel/coarse/4",
                "/eos/active/wheel/coarse/7",
                "/eos/softkey/1",
                "/eos/softkey/1",
                "/eos/key/more_softkeys",
            ]
        );
        assert_eq!(c.page, 1, "pattern / grid didn't move the fader page");
        tap(&mut c, "button.alt");
        assert_eq!(c.pad_mode, "keypad");
    }

    #[test]
    fn a_replugged_surface_gets_everything_back() {
        let now = Instant::now();
        let mut c = fire();
        c.prog_only = true;
        c.startup();
        c.tick(now + Duration::from_millis(100));
        c.on_control(
            ControlEvent {
                control: "button.shift".into(),
                kind: EventKind::Press,
            },
            now,
        );
        c.midi_out.clear();
        c.surface_back(now);
        let out = std::mem::take(&mut c.midi_out);
        assert!(out.contains(&vec![0xB0, 0x1B, 2]), "mode light: keypad");
        // Keypad pads are lit again (RGB SysEx), and the screen redraws.
        assert!(out
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x47, 0x7F, 0x43, 0x65])));
        c.tick(now + Duration::from_millis(200));
        assert!(c
            .midi_out
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x47, 0x7F, 0x43, 0x0E])));
        assert!(
            !c.down.contains("button.shift"),
            "nothing held after replugging"
        );
    }

    #[test]
    fn fader_knob_nudges() {
        let mut c = core();
        c.levels.insert(4, 0.5);
        c.fader_nudge(4, 5, Instant::now());
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(0.55)]);
    }

    #[test]
    fn launchpad_virtual_faders() {
        let mut c = launchpad();
        let t0 = Instant::now();
        c.startup();
        c.midi_out.clear();
        c.osc_out.clear();
        // Column 3, rows 2-8: row 5 (4th pad of 7) -> fader 3 at 4/7.
        c.on_midi(&[0x90, 53, 127], t0);
        assert_eq!(c.osc_out[0].addr, "/eos/fader/1/3");
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(4.0 / 7.0)]);
        assert!(c.midi_out.contains(&vec![0x90, 23, palette::BLUE]));
        assert!(c.midi_out.contains(&vec![0x90, 53, palette::RED]));
        assert!(c.midi_out.contains(&vec![0x90, 63, 0]));
        // Lowest strip pad -> 0%.
        c.osc_out.clear();
        c.on_midi(&[0x90, 23, 127], t0);
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(0.0)]);
        // Bottom row: bump 3 lights the whole strip while held.
        c.midi_out.clear();
        c.osc_out.clear();
        c.on_midi(&[0x90, 13, 127], t0 + Duration::from_secs(1));
        assert_eq!(c.osc_out[0].args, vec![OscType::Float(1.0)]);
        assert!(c.midi_out.contains(&vec![0x90, 83, palette::RED]));
        c.on_midi(&[0x90, 13, 0], t0 + Duration::from_secs(2));
        // Eos moves fader 9: the side column (notes 29..89 bottom to top) follows.
        c.midi_out.clear();
        let full = EosEvent::FaderLevel {
            bank: 1,
            index: 9,
            level: 1.0,
        };
        c.on_eos(full, t0 + Duration::from_secs(3));
        assert!(c.midi_out.contains(&vec![0x90, 29, palette::BLUE]));
        assert!(c.midi_out.contains(&vec![0x90, 89, palette::RED]));
        // GO on the first top button.
        c.osc_out.clear();
        c.on_midi(&[0xB0, 104, 127], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/go_0"]);
    }

    #[test]
    fn launchpad_strips_follow_small_eos_changes() {
        let mut c = launchpad();
        let t0 = Instant::now();
        c.startup();
        for (level, lit) in [
            (0.1, 1),
            (0.3, 2),
            (0.5, 4),
            (0.62, 4),
            (0.66, 5),
            (1.0, 7),
            (0.0, 0),
        ] {
            c.midi_out.clear();
            c.on_eos(
                EosEvent::FaderLevel {
                    bank: 1,
                    index: 2,
                    level,
                },
                t0,
            );
            let on: Vec<u8> = (2..=8u8)
                .filter(|r| c.midi_out.iter().any(|m| m[1] == r * 10 + 2 && m[2] != 0))
                .collect();
            assert_eq!(on.len(), lit, "level {level}: {on:?}");
        }
    }

    #[test]
    fn launchpad_lock_sequence() {
        let mut c = launchpad();
        let t0 = Instant::now();
        c.startup();
        let sweep = |c: &mut Core, t: Instant| {
            for cc in [111u8, 110, 109, 108] {
                c.on_midi(&[0xB0, cc, 127], t);
                c.on_midi(&[0xB0, cc, 0], t);
            }
        };
        sweep(&mut c, t0);
        assert!(lock(&c.status).locked);
        assert!(c.pad_mode.is_empty(), "lock leaves no pad mode on");
        // The padlock goes out as RGB SysEx.
        assert!(c.midi_out.iter().any(|m| m[0] == 0xF0 && m[6] == 0x0B));
        c.osc_out.clear();
        c.on_midi(&[0x90, 53, 127], t0);
        c.on_midi(&[0xB0, 104, 127], t0); // GO
        assert!(c.osc_out.is_empty(), "locked: {:?}", addrs(&mut c));
        // Eos changes don't paint over the lock.
        c.midi_out.clear();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 3,
                level: 1.0,
            },
            t0,
        );
        assert!(c.midi_out.is_empty());
        // The icon animates.
        c.tick(t0 + Duration::from_millis(100));
        assert!(!c.midi_out.is_empty());
        // Same sweep unlocks; the strip shows Eos's level again.
        c.midi_out.clear();
        sweep(&mut c, t0 + Duration::from_secs(1));
        assert!(!lock(&c.status).locked);
        assert!(c.midi_out.contains(&vec![0x90, 83, palette::RED]));
        c.on_midi(&[0x90, 53, 127], t0 + Duration::from_secs(2));
        assert_eq!(
            addrs(&mut c),
            vec!["/eos/key/console_lockout", "/eos/fader/1/3"]
        );
    }

    #[test]
    fn lock_follows_and_drives_the_console() {
        let mut c = core();
        let t0 = Instant::now();
        c.startup();
        c.mapping.file.lock.lock_eos = true;
        c.osc_out.clear();
        // Shift+Escape on Eos locks the surface; unlocking Eos unlocks it.
        c.on_eos(EosEvent::Locked(true), t0);
        assert!(lock(&c.status).locked);
        assert!(c.osc_out.is_empty(), "no toggle back to Eos");
        c.on_eos(EosEvent::Locked(false), t0);
        assert!(!lock(&c.status).locked);
        // Locking from the surface/app locks the console too, once.
        c.set_locked(true, t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/console_lockout"]);
        c.on_eos(EosEvent::Locked(true), t0);
        assert!(c.osc_out.is_empty());
        c.set_locked(false, t0);
        assert_eq!(addrs(&mut c), vec!["/eos/key/console_lockout"]);
        assert!(!lock(&c.status).locked);
    }

    #[test]
    fn locked_xtouch_faders_go_back() {
        let mut c = core();
        let t0 = Instant::now();
        c.startup();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 2,
                level: 0.5,
            },
            t0,
        );
        c.set_locked(true, t0);
        c.osc_out.clear();
        c.midi_out.clear();
        c.on_midi(&[0xB0, 2, 100], t0 + Duration::from_secs(2));
        c.on_midi(&[0xB0, 2, 120], t0 + Duration::from_secs(2));
        assert!(c.osc_out.is_empty());
        c.tick(t0 + Duration::from_secs(3));
        let raw = c.mapping.file.to_surface("fader.2", 0.5);
        assert!(c.midi_out.contains(&vec![0xB0, 2, raw]), "{:?}", c.midi_out);
        // A slow sequence doesn't count.
        let seq = c.mapping.file.lock.sequence.clone();
        assert!(!seq.is_empty());
        c.set_locked(false, t0);
        for (i, _) in seq.iter().enumerate() {
            let note = if i % 2 == 0 { 49 } else { 50 };
            c.on_midi(&[0x90, note, 127], t0 + Duration::from_secs(10 * i as u64));
        }
        assert!(!lock(&c.status).locked);
    }

    #[test]
    fn launchpad_palette_mode_fires_palettes() {
        let mut c = launchpad();
        let t0 = Instant::now();
        c.startup();
        c.osc_out.clear();
        // Top 5 = colour palettes: asks Eos how many there are.
        c.on_midi(&[0xB0, 108, 127], t0);
        c.on_midi(&[0xB0, 108, 0], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/get/cp/count"]);
        c.on_eos(
            EosEvent::PaletteCount {
                kind: "cp".into(),
                count: 1,
            },
            t0,
        );
        assert_eq!(addrs(&mut c), vec!["/eos/get/cp/index/0"]);
        c.midi_out.clear();
        let red = EosEvent::Palette {
            kind: "cp".into(),
            index: 0,
            number: "12".into(),
            label: "Deep Red".into(),
        };
        c.on_eos(red, t0);
        // First slot is the top-left pad, coloured from its label.
        assert!(c.midi_out.contains(&vec![0x90, 81, palette::RED]));
        c.on_midi(&[0x90, 81, 127], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/cp/12/fire"]);
        // Tap top 5 again: back to faders, pads move no fader while in the mode.
        c.on_midi(&[0xB0, 108, 127], t0);
        c.on_midi(&[0x90, 53, 127], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/fader/1/3"]);
    }

    #[test]
    fn launchpad_hold_shows_fader_pages() {
        let mut c = launchpad();
        let t0 = Instant::now();
        c.startup();
        c.osc_out.clear();
        c.on_midi(&[0xB0, 111, 127], t0); // hold top 8
        assert!(addrs(&mut c)
            .iter()
            .any(|a| a.starts_with("/eos/fader/2/config/1/")));
        // Second pad on the top row = page 2.
        c.on_midi(&[0x90, 82, 127], t0);
        let sent = addrs(&mut c);
        assert!(
            sent.iter().any(|a| a.starts_with("/eos/fader/1/config/2/")),
            "{sent:?}"
        );
        // Let go: the strips come back.
        c.midi_out.clear();
        c.on_midi(&[0xB0, 111, 0], t0);
        assert!(!c.midi_out.is_empty());
        c.on_midi(&[0x90, 53, 127], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/fader/1/3"]);
    }

    #[test]
    fn new_selection_drops_the_old_wheel_list() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_eos(EosEvent::ActiveChan("1 [0] Spot".into()), t0);
        eos_wheel(&mut c, 9, "Iris  [50]");
        // Another fixture whose list is shorter and has no iris.
        c.on_eos(EosEvent::ActiveChan("2 [0] Wash".into()), t0);
        eos_wheel(&mut c, 1, "Intens  [0]");
        c.osc_out.clear();
        c.on_midi(&[0xB0, 40, 65], t0); // B top 4 = iris
        assert!(
            wheel(&mut c, "/eos/active/wheel/coarse/9").is_empty(),
            "stale wheel 9 must not be turned"
        );
    }

    #[test]
    fn colour_encoders_use_the_wheels_eos_lists() {
        let mut c = core();
        // Eos lists the selection's wheels; no channel count has arrived.
        eos_wheel(&mut c, 1, "Intens  [100]");
        eos_wheel(&mut c, 5, "Hue  [120]");
        eos_wheel(&mut c, 6, "Saturatn  [80]");
        eos_wheel(&mut c, 7, "CTC  [3200]");
        c.osc_out.clear();
        c.on_midi(&[0xB0, 12, 65], Instant::now()); // hue coarse
        c.on_midi(&[0xB0, 15, 63], Instant::now()); // sat fine
        c.on_midi(&[0xB0, 16, 65], Instant::now()); // cct coarse
        assert_eq!(wheel(&mut c, "/eos/active/wheel/coarse/5"), vec![1.0]);
        assert_eq!(wheel(&mut c, "/eos/active/wheel/fine/6"), vec![-1.0]);
        assert_eq!(wheel(&mut c, "/eos/active/wheel/coarse/7"), vec![1.0]);
        let st = lock(&c.status);
        assert_eq!(
            st.param_text.get("color/hue").map(String::as_str),
            Some("120")
        );
        assert!((st.params["color/hue"] - 120.0 / 360.0).abs() < 1e-4);
    }

    #[test]
    fn pan_encoder_sends_relative_ticks() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_midi(&[0xB0, 18, 65], t0); // nudge from centre
        c.on_midi(&[0xB0, 18, 67], t0);
        c.on_midi(&[0xB0, 18, 66], t0);
        assert_eq!(wheel(&mut c, "/eos/wheel/coarse/pan"), vec![1.0, 2.0, -1.0]);
        c.on_midi(&[0xB0, 20, 63], t0); // fine pan
        assert_eq!(wheel(&mut c, "/eos/wheel/fine/pan"), vec![-1.0]);
        assert!(
            !c.osc_out.iter().any(|m| m.addr.starts_with("/eos/param/")),
            "never sets an absolute value"
        );
    }

    #[test]
    fn encoder_first_message_far_from_centre_does_not_jump() {
        let mut c = core();
        c.enc_prev.clear();
        c.on_midi(&[0xB0, 18, 100], Instant::now());
        assert!(
            c.osc_out.is_empty(),
            "stale knob position must not cause a jump"
        );
        c.on_midi(&[0xB0, 18, 101], Instant::now());
        assert_eq!(wheel(&mut c, "/eos/wheel/coarse/pan"), vec![1.0]);
    }

    #[test]
    fn encoder_recentres_before_its_end_stop() {
        let mut c = core();
        c.startup();
        c.midi_out.clear();
        c.on_midi(&[0xB0, 18, 70], Instant::now());
        c.on_midi(&[0xB0, 18, 120], Instant::now());
        assert_eq!(c.midi_out.last().unwrap(), &vec![0xB0, 18, 64]);
        c.osc_out.clear();
        c.on_midi(&[0xB0, 18, 65], Instant::now());
        assert_eq!(wheel(&mut c, "/eos/wheel/coarse/pan"), vec![1.0]);
    }

    #[test]
    fn rings_follow_selection() {
        let mut c = core();
        c.startup();
        // Nothing selected: top row dark, pan/tilt lit.
        assert!(c.midi_out.contains(&vec![0xB0, 10, 0]));
        assert!(c.midi_out.contains(&vec![0xB0, 18, 64]));
        c.midi_out.clear();
        c.on_eos(EosEvent::SelectedCount(3), Instant::now());
        assert!(c.midi_out.contains(&vec![0xB0, 10, 64]));
    }

    #[test]
    fn top_row_only_with_selection() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_midi(&[0xB0, 10, 65], t0);
        assert!(c.osc_out.is_empty(), "zoom ignored with nothing selected");
        c.on_eos(EosEvent::SelectedCount(2), t0);
        c.osc_out.clear();
        c.on_midi(&[0xB0, 10, 65], t0);
        c.on_midi(&[0xB0, 12, 63], t0); // hue coarse
        assert_eq!(wheel(&mut c, "/eos/wheel/coarse/zoom"), vec![1.0]);
        assert_eq!(wheel(&mut c, "/eos/wheel/coarse/hue"), vec![-1.0]);
    }

    #[test]
    fn bursts_only_send_the_latest_fader_level() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_midi(&[0xB0, 3, 10], t0);
        c.on_midi(&[0xB0, 3, 50], t0);
        c.on_midi(&[0xB0, 4, 20], t0);
        c.on_midi(&[0xB0, 3, 90], t0);
        c.on_midi(&[0x90, 54, 127], t0); // GO
        coalesce(&mut c);
        assert_eq!(
            addrs(&mut c),
            vec!["/eos/fader/1/4", "/eos/fader/1/3", "/eos/key/go_0"]
        );
    }

    #[test]
    fn slow_motor_is_not_mistaken_for_a_hand() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 9,
                level: 0.8,
            },
            t0,
        );
        c.osc_out.clear();
        // Motor still creeping up a second later.
        for (ms, v) in [(800, 40), (900, 60), (1000, 80), (1100, 95)] {
            c.on_midi(&[0xB0, 9, v], t0 + Duration::from_millis(ms));
        }
        assert!(
            c.osc_out.is_empty(),
            "motor travel leaked to Eos: {:?}",
            c.osc_out
        );
        // Then a hand pulls it back down: that goes to Eos.
        c.on_midi(&[0xB0, 9, 70], t0 + Duration::from_millis(3000));
        assert_eq!(addrs(&mut c), vec!["/eos/fader/1/9"]);
    }

    #[test]
    fn layer_b_faders_only_act_when_touched() {
        let mut c = core();
        let t0 = Instant::now();
        eos_wheel(&mut c, 1, "Intens  [50]");
        c.osc_out.clear();
        c.on_midi(&[0xB0, 28, 100], t0); // layer change moves the fader: ignored
        assert!(c.osc_out.is_empty());
        c.on_midi(&[0xB0, 111, 127], t0); // touch fader B1
        c.on_midi(&[0xB0, 28, 64], t0);
        assert_eq!(addrs(&mut c), vec!["/eos/param/intens"]);
        c.on_midi(&[0xB0, 111, 0], t0); // let go
        c.on_midi(&[0xB0, 28, 20], t0);
        assert!(c.osc_out.is_empty());
        // A big jump on an encoder (layer switch) is not a turn.
        c.osc_out.clear();
        c.on_midi(&[0xB0, 38, 64], t0);
        c.on_midi(&[0xB0, 38, 100], t0);
        assert!(c.osc_out.is_empty(), "{:?}", c.osc_out);
    }

    #[test]
    fn touch_sensors_decide_hand_or_motor() {
        let mut c = core();
        let t0 = Instant::now();
        c.on_midi(&[0xB0, 105, 0], t0); // surface reports touch at all
        c.on_eos(
            EosEvent::FaderLevel {
                bank: 1,
                index: 5,
                level: 0.5,
            },
            t0,
        );
        c.osc_out.clear();
        c.on_midi(&[0xB0, 5, 20], t0 + Duration::from_secs(5)); // untouched: motor
        assert!(c.osc_out.is_empty());
        c.on_midi(&[0xB0, 105, 127], t0 + Duration::from_secs(6));
        c.on_midi(&[0xB0, 5, 90], t0 + Duration::from_secs(6));
        assert_eq!(addrs(&mut c), vec!["/eos/fader/1/5"]);
    }

    #[test]
    fn hue_turns_the_colour_wheel_on_movers() {
        let mut c = core();
        eos_wheel(&mut c, 4, "Color Select  [Red]");
        c.osc_out.clear();
        c.on_midi(&[0xB0, 12, 65], Instant::now());
        assert_eq!(wheel(&mut c, "/eos/active/wheel/coarse/4"), vec![1.0]);
        assert_eq!(
            lock(&c.status)
                .param_text
                .get("color/hue")
                .map(String::as_str),
            Some("Red")
        );
        // With an LED in the selection too, hue goes to Hue.
        eos_wheel(&mut c, 7, "Hue  [10]");
        c.on_midi(&[0xB0, 12, 66], Instant::now());
        assert_eq!(wheel(&mut c, "/eos/active/wheel/coarse/7"), vec![1.0]);
    }

    #[test]
    fn calibrated_motor_stays_off_its_end_stops() {
        let mut f = Mapping::parse(include_str!("../mappings/xtouch-compact.eosmap")).unwrap();
        f.travel.insert("fader.9".into(), [10, 116]);
        assert_eq!(f.to_surface("fader.9", 0.0), 12);
        assert_eq!(f.to_surface("fader.9", 1.0), 114);
        assert_eq!(
            f.to_surface("fader.1", 0.0),
            0,
            "uncalibrated faders use the full range"
        );
        assert_eq!(f.from_surface("fader.9", 10.0 / 127.0), 0.0);
    }

    #[test]
    fn shutdown_zeroes_motors_only() {
        let mut c = core();
        c.shutdown();
        assert!(c.midi_out.contains(&vec![0xB0, 1, 0]));
        assert!(c.midi_out.contains(&vec![0xB0, 23, 0]));
        assert!(c.osc_out.is_empty(), "Eos faders must not be touched");
    }

    #[test]
    fn learn_mode_records_without_sending() {
        let mut c = core();
        lock(&c.status).learn = true;
        c.on_midi(&[0x90, 54, 127], Instant::now());
        assert!(c.osc_out.is_empty());
        assert_eq!(
            lock(&c.status).last_control.as_ref().unwrap().0.control,
            "note.54"
        );
    }

    #[test]
    fn encoder_delta_wraps() {
        assert_eq!(encoder_delta(65, None), 1);
        assert_eq!(encoder_delta(0, Some(127)), 1);
        assert_eq!(encoder_delta(127, Some(0)), -1);
    }
}
