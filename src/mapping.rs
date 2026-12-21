//! `.eosmap` mapping files (TOML).
//!
//! A mapping says which control on a surface does which Eos action. Ranges
//! like `fader.1..10` expand into one binding per index, paired in order with
//! any range in the action (`{ fader = "1..10" }`).

use std::collections::BTreeMap;

use anyhow::{anyhow, bail, Context, Result};
use rosc::OscType;
use serde::{Deserialize, Serialize};

use crate::devices::{palette, Device};

pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MappingFile {
    pub format: u32,
    #[serde(default)]
    pub name: String,
    /// Device id from the registry, e.g. `xtouch-compact`.
    pub device: String,
    /// What each status light shows (the Fire's four lights beside the mute
    /// buttons), top first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<StatusLight>,
    #[serde(default)]
    pub fader_bank: FaderBank,
    #[serde(default)]
    pub behaviour: Behaviour,
    #[serde(default)]
    pub feedback: FeedbackCfg,
    /// Per-fader calibration: the MIDI values a fader really sends at the
    /// bottom and top of its travel, e.g. `"fader.9" = [10, 116]`. Motors are
    /// never driven past these, so they don't strain against the end stops.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub travel: BTreeMap<String, [u8; 2]>,
    /// Surface lock: a button sequence that locks out every control.
    #[serde(default, skip_serializing_if = "LockCfg::is_default")]
    pub lock: LockCfg,
    /// Programming keypad: buttons that, held together, show or hide it.
    #[serde(default, skip_serializing_if = "KeypadCfg::is_default")]
    pub keypad: KeypadCfg,
    #[serde(default, rename = "bind")]
    pub binds: Vec<BindSpec>,
}

/// The programming keypad (pads bound with `when = "keypad"`). Besides any
/// `{ mode = "keypad" }` button, pressing all of `chord` together toggles it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeypadCfg {
    pub chord: Vec<String>,
    /// Which side of the grid the number pad sits on.
    pub side: KeypadSide,
    /// Colour of the chord buttons while the keypad shows (palette number or
    /// name). Unset = green.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<toml::Value>,
    /// Keep the other mode buttons (palettes, pages) lit and working while the
    /// keypad shows. Off = they go dark and do nothing until it's hidden.
    pub keep_modes: bool,
}

/// Keypad pads are written in the mapping with the number pad block (the
/// first 6 columns: digits, + - Thru Enter, @ Full Out Level, +% -% Home Sneak)
/// on the left. `right` moves that block to the right-hand edge and the other
/// keys across to sit beside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeypadSide {
    #[default]
    Left,
    Right,
}

/// What a status light shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusLight {
    #[default]
    Off,
    /// Green while Eos is talking to the bridge, red when it stops (dull red
    /// before it has answered at all).
    Eos,
    /// Flashes green while a cue is waiting to go, red while one is fading.
    Cue,
    /// Green while channels are selected.
    Selection,
    /// Red while the surface is locked.
    Lock,
    /// Green while the programming keypad is showing.
    Keypad,
}

impl StatusLight {
    pub const ALL: [StatusLight; 6] = [
        StatusLight::Off,
        StatusLight::Eos,
        StatusLight::Cue,
        StatusLight::Selection,
        StatusLight::Lock,
        StatusLight::Keypad,
    ];

    pub fn name(self) -> &'static str {
        match self {
            StatusLight::Off => "Off",
            StatusLight::Eos => "Eos connection",
            StatusLight::Cue => "Cue pending / fading",
            StatusLight::Selection => "Channels selected",
            StatusLight::Lock => "Surface locked",
            StatusLight::Keypad => "Keypad showing",
        }
    }
}

/// Columns of the number pad block that `side` moves.
const NUMPAD_COLS: u8 = 6;

impl KeypadCfg {
    fn is_default(&self) -> bool {
        self.chord.is_empty()
            && self.side == KeypadSide::Left
            && self.color.is_none()
            && !self.keep_modes
    }

    /// Default colour of the chord buttons while the keypad shows.
    pub const DEFAULT_COLOR: u8 = 17; // "green"

    /// The chord buttons' colour while the keypad shows.
    pub fn color_value(&self) -> u8 {
        self.color
            .as_ref()
            .and_then(|c| parse_color(c).ok())
            .unwrap_or(Self::DEFAULT_COLOR)
    }
}

fn pad_rc(control: &str) -> Option<(u8, u8)> {
    let mut it = control.strip_prefix("pad.")?.split('.');
    let r = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    it.next().is_none().then_some((r, c))
}

impl Mapping {
    /// Widest column the keypad layout uses.
    fn keypad_width(&self) -> u8 {
        self.bindings
            .iter()
            .filter(|b| b.when == Condition::Keypad)
            .filter_map(|b| pad_rc(&b.control))
            .map(|(_, c)| c)
            .max()
            .unwrap_or(0)
    }

    /// The keypad binding's pad (as written in the file) that a physical pad
    /// shows, on a grid `cols` wide. `None` for pads the keypad leaves dark.
    pub fn keypad_logical(&self, physical: &str, cols: u8) -> Option<String> {
        let (r, p) = pad_rc(physical)?;
        let used = self.keypad_width();
        if self.file.keypad.side == KeypadSide::Left || used <= NUMPAD_COLS || cols < used {
            return Some(physical.to_string());
        }
        // A blank column right after the number pad block is a spacer: on the
        // right it goes between the other keys and the number pad instead.
        let spacer = !self.bindings.iter().any(|b| {
            b.when == Condition::Keypad
                && pad_rc(&b.control).is_some_and(|(_, c)| c == NUMPAD_COLS + 1)
        });
        let first = if spacer {
            NUMPAD_COLS + 2
        } else {
            NUMPAD_COLS + 1
        };
        let c = if p > cols - NUMPAD_COLS {
            p - (cols - NUMPAD_COLS)
        } else {
            let c = p + first - 1;
            let c = c.checked_sub(cols - used)?;
            if c < first || c > used {
                return None;
            }
            c
        };
        Some(format!("pad.{r}.{c}"))
    }

    /// The mapping as a programming surface uses it: without the bindings that
    /// belong to the main surface (faders, fader pads, bumps, fader page).
    pub fn for_programming(mut self) -> Self {
        self.bindings.retain(|b| {
            !matches!(
                b.action,
                Action::Fader(_)
                    | Action::FaderStep { .. }
                    | Action::Bump(_)
                    | Action::BankUp
                    | Action::BankDown
            )
        });
        self
    }

    /// The keypad binding for a physical pad, if the keypad puts a key there.
    pub fn keypad_binding(&self, physical: &str, cols: u8) -> Option<&Binding> {
        let logical = self.keypad_logical(physical, cols)?;
        self.bindings
            .iter()
            .find(|b| b.control == logical && b.when == Condition::Keypad && !b.shift)
    }
}

/// MIDI steps a calibrated motor fader stays away from its measured ends.
const MOTOR_END_MARGIN: f32 = 2.0;

impl MappingFile {
    /// Calibration for a control. Layer B faders on the X-Touch are the same
    /// physical faders as layer A, so `fader.b.9` uses `fader.9`'s calibration.
    fn travel_of(&self, control: &str) -> Option<&[u8; 2]> {
        self.travel
            .get(control)
            .or_else(|| self.travel.get(&control.replace(".b.", ".")))
    }

    fn range(&self, control: &str) -> (f32, f32) {
        match self.travel_of(control) {
            Some([lo, hi]) if hi.min(&127) > lo && hi.min(&127) - lo >= 10 => {
                (*lo as f32, (*hi).min(127) as f32)
            }
            _ => (0.0, 127.0),
        }
    }

    /// Value from the surface (0..1 of the MIDI range) -> Eos level.
    #[allow(clippy::wrong_self_convention)]
    pub fn from_surface(&self, control: &str, v: f32) -> f32 {
        let (lo, hi) = self.range(control);
        ((v * 127.0 - lo) / (hi - lo)).clamp(0.0, 1.0)
    }

    /// Eos level -> MIDI value for a motor. A calibrated fader is kept a
    /// couple of steps inside its measured ends: driving a motor right onto the
    /// value it reads at its end stop makes it hunt up and down around it.
    pub fn to_surface(&self, control: &str, level: f32) -> u8 {
        let (mut lo, mut hi) = self.range(control);
        if self.travel_of(control).is_some() && (lo, hi) != (0.0, 127.0) {
            lo += MOTOR_END_MARGIN;
            hi -= MOTOR_END_MARGIN;
        }
        (lo + level.clamp(0.0, 1.0) * (hi - lo))
            .round()
            .clamp(0.0, 127.0) as u8
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// UDP both ways. Eos needs this computer's IP as its OSC TX IP.
    #[default]
    Udp,
    /// TCP to Eos's OSC server, OSC 1.0 length-prefixed (Eos port 3032).
    Tcp,
    /// TCP to Eos's OSC server, OSC 1.1 SLIP framing (Eos port 3037).
    TcpSlip,
}

impl Transport {
    pub fn default_port(self) -> u16 {
        match self {
            Transport::Udp => 8082,
            Transport::Tcp => 3032,
            Transport::TcpSlip => 3037,
        }
    }
}

/// Connection settings. These live in the app settings, not the mapping file.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct EosConfig {
    pub transport: Transport,
    pub host: String,
    /// Eos OSC TCP server port (TCP transports only).
    pub tcp_port: u16,
    /// Eos "OSC UDP RX" port: where we send.
    pub send_port: u16,
    /// Eos "OSC UDP TX" port: where we listen.
    pub listen_port: u16,
    /// Eos user number for `/eos/out/user/<n>/...`.
    pub user: u32,
}

impl Default for EosConfig {
    fn default() -> Self {
        Self {
            transport: Transport::Udp,
            host: "127.0.0.1".into(),
            tcp_port: 3032,
            send_port: 8082,
            listen_port: 8081,
            user: 1,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FaderBank {
    pub index: u32,
    pub count: u32,
}

impl Default for FaderBank {
    fn default() -> Self {
        Self {
            index: 1,
            count: 10,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Behaviour {
    /// How close (0..1) a non-motor fader must get to the Eos level before it takes over.
    pub pickup_tolerance: f32,
    /// Delay after paging before motors are refreshed.
    pub page_sync_delay_ms: u64,
    /// Also set Eos faders in the bank to 0 when the bridge quits (off by default:
    /// it would black out anything live on those faders).
    pub zero_eos_faders_on_exit: bool,
    /// Drive motor faders to 0 when the bridge quits.
    pub zero_motors_on_exit: bool,
    /// How often to ask Eos for the selection count (ms), in case it doesn't push it.
    pub selection_poll_ms: u64,
}

impl Default for Behaviour {
    fn default() -> Self {
        Self {
            pickup_tolerance: 0.03,
            page_sync_delay_ms: 200,
            zero_eos_faders_on_exit: false,
            zero_motors_on_exit: true,
            selection_poll_ms: 1500,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FeedbackCfg {
    /// Control whose LED ring shows the current fader page.
    pub page_ring: Option<String>,
}

/// Surface lock. Pressing `sequence` in order (each press within `window_ms`
/// of the last) locks or unlocks the surface. While locked, faders, pads,
/// buttons and encoders do nothing; motor faders go back to the Eos level.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LockCfg {
    pub sequence: Vec<String>,
    pub window_ms: u64,
    /// Gradient for the lock icon on pad surfaces, as "#rrggbb" colours.
    pub colors: Vec<String>,
    /// Gradient cycles per second (0 = still).
    pub speed: f32,
    /// Lock and unlock with the console (Shift+Escape on Eos).
    pub follow_eos: bool,
    /// Locking the surface also locks the console (`/eos/key/console_lockout`).
    pub lock_eos: bool,
}

impl Default for LockCfg {
    fn default() -> Self {
        Self {
            sequence: vec![],
            window_ms: 3000,
            colors: vec!["#ff2a6d".into(), "#7b2cff".into(), "#05d9e8".into()],
            speed: 0.4,
            follow_eos: true,
            lock_eos: false,
        }
    }
}

impl LockCfg {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The gradient stops as RGB. Bad entries are skipped; never empty.
    pub fn rgb_stops(&self) -> Vec<[u8; 3]> {
        let stops: Vec<[u8; 3]> = self.colors.iter().filter_map(|c| parse_hex(c)).collect();
        if stops.is_empty() {
            vec![[255, 42, 109]]
        } else {
            stops
        }
    }
}

/// "#rrggbb" (or "rrggbb") -> RGB.
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

pub fn to_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BindSpec {
    pub control: String,
    pub action: toml::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pickup: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motor: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<toml::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_active: Option<toml::Value>,
    /// Only while SHIFT is held; then it replaces the control's usual job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<bool>,
}

// ---------------------------------------------------------------------------
// Resolved form used by the engine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Fader(u32),
    /// One pad of a virtual fader made of pads (Launchpad): pressing it sets
    /// `fader` to `step / steps` (the bottom pad, step 1, sets 0), and it lights
    /// while the fader is at or above that level.
    FaderStep {
        fader: u32,
        step: u8,
        steps: u8,
    },
    /// Switch the pad grid to another view: `cp`/`fp`/`bp`/`ip`/`preset`
    /// (palettes and presets to fire) or `pages` (fader page overview).
    /// `hold`: only while the button is held; otherwise press toggles.
    Mode {
        mode: String,
        hold: bool,
    },
    Bump(u32),
    Key(String),
    Param {
        path: String,
        step: f32,
    },
    BankUp,
    BankDown,
    Sub(u32),
    Macro(u32),
    Osc {
        addr: String,
        args: Vec<OscType>,
    },
    Cmd(String),
}

impl Action {
    pub fn describe(&self) -> String {
        match self {
            Action::Fader(n) => format!("Fader {n}"),
            Action::FaderStep { fader, step, steps } => {
                if *step <= 1 {
                    format!("Fader {fader} · 0%")
                } else {
                    format!(
                        "Fader {fader} · {:.0}%",
                        *step as f32 / *steps as f32 * 100.0
                    )
                }
            }
            Action::Bump(n) => format!("Bump {n}"),
            Action::Mode { mode, hold } => {
                let name = mode_name(mode);
                if *hold {
                    format!("Hold: {name}")
                } else {
                    format!("Show {name}")
                }
            }
            Action::Key(k) if k == "go_0" => "GO".into(),
            Action::Key(k) if k == "stop" => "Stop / Back".into(),
            Action::Key(k) => format!("Key {k}"),
            Action::Param { path, step } => {
                let name = match path.as_str() {
                    "color/hue" => "Hue",
                    "color/sat" => "Saturation",
                    "ctc" => "CCT",
                    "pan" => "Pan",
                    "tilt" => "Tilt",
                    "zoom" => "Zoom",
                    other => other,
                };
                let speed = if *step >= 0.01 { "coarse" } else { "fine" };
                format!("{name} · {speed}")
            }
            Action::BankUp => "Bank up".into(),
            Action::BankDown => "Bank down".into(),
            Action::Sub(n) => format!("Sub {n}"),
            Action::Macro(n) => format!("Macro {n}"),
            Action::Osc { addr, .. } => format!("OSC {addr}"),
            Action::Cmd(c) => format!("Cmd \"{c}\""),
        }
    }
}

impl Action {
    /// Level a fader-step pad sets, and the level at which it lights.
    pub fn step_levels(step: u8, steps: u8) -> (f32, f32) {
        let at = step as f32 / steps.max(1) as f32;
        (if step <= 1 { 0.0 } else { at }, at)
    }

    /// The `action = ...` value as written in a mapping file.
    pub fn to_toml(&self) -> toml::Value {
        use toml::Value as V;
        let table = |pairs: Vec<(&str, V)>| {
            V::Table(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        };
        let int = |n: u32| V::Integer(n as i64);
        match self {
            Action::Fader(n) => table(vec![("fader", int(*n))]),
            Action::FaderStep { fader, step, steps } => table(vec![
                ("strip", int(*fader)),
                ("step", int(*step as u32)),
                ("steps", int(*steps as u32)),
            ]),
            Action::Bump(n) => table(vec![("bump", int(*n))]),
            Action::Mode { mode, hold } => {
                let mut pairs = vec![("mode", V::String(mode_key(mode).into()))];
                if *hold {
                    pairs.push(("hold", V::Boolean(true)));
                }
                table(pairs)
            }
            Action::Sub(n) => table(vec![("sub", int(*n))]),
            Action::Macro(n) => table(vec![("macro", int(*n))]),
            Action::Key(k) if k == "go_0" => V::String("go".into()),
            Action::Key(k) if k == "stop" => V::String("stop".into()),
            Action::Key(k) => table(vec![("key", V::String(k.clone()))]),
            Action::Cmd(c) => table(vec![("cmd", V::String(c.clone()))]),
            Action::BankUp => V::String("bank_up".into()),
            Action::BankDown => V::String("bank_down".into()),
            Action::Param { path, step } => table(vec![
                ("param", V::String(path.clone())),
                (
                    "step",
                    V::Float(((*step as f64) * 10000.0).round() / 10000.0),
                ),
            ]),
            Action::Osc { addr, args } => {
                let args = args
                    .iter()
                    .filter_map(|a| match a {
                        OscType::Int(i) => Some(V::Integer(*i as i64)),
                        OscType::Float(f) => Some(V::Float(*f as f64)),
                        OscType::String(s) => Some(V::String(s.clone())),
                        OscType::Bool(b) => Some(V::Boolean(*b)),
                        _ => None,
                    })
                    .collect();
                table(vec![
                    ("osc", V::String(addr.clone())),
                    ("args", V::Array(args)),
                ])
            }
        }
    }
}

impl Condition {
    pub fn as_str(&self) -> Option<&'static str> {
        match self {
            Condition::Always => None,
            Condition::FixtureSelected => Some("fixture_selected"),
            Condition::NothingSelected => Some("nothing_selected"),
            Condition::Keypad => Some("keypad"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Always,
    FixtureSelected,
    NothingSelected,
    /// Only in the programming keypad mode; such a pad replaces the pad's
    /// usual binding while the keypad is showing.
    Keypad,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub control: String,
    pub label: Option<String>,
    pub action: Action,
    pub pickup: bool,
    pub motor: bool,
    pub when: Condition,
    pub color: Option<u8>,
    pub color_active: Option<u8>,
    /// Only while SHIFT is held (`button.shift`).
    pub shift: bool,
}

#[derive(Debug, Clone)]
pub struct Mapping {
    pub file: MappingFile,
    pub bindings: Vec<Binding>,
}

impl Mapping {
    pub fn parse(text: &str) -> Result<MappingFile> {
        let file: MappingFile = toml::from_str(text)?;
        if file.format != FORMAT_VERSION {
            bail!(
                "unsupported mapping format {} (this build reads format {FORMAT_VERSION})",
                file.format
            );
        }
        Ok(file)
    }

    /// Turn resolved bindings back into a file (one `[[bind]]` per control).
    pub fn to_file(&self) -> MappingFile {
        let mut file = self.file.clone();
        file.binds = self
            .bindings
            .iter()
            .map(|b| BindSpec {
                control: b.control.clone(),
                action: b.action.to_toml(),
                label: b.label.clone().filter(|l| !l.is_empty()),
                pickup: (!b.pickup).then_some(false),
                motor: None,
                when: b.when.as_str().map(str::to_string),
                color: b.color.map(|c| toml::Value::Integer(c as i64)),
                color_active: b.color_active.map(|c| toml::Value::Integer(c as i64)),
                shift: b.shift.then_some(true),
            })
            .collect();
        file
    }

    /// Expand ranges, resolve actions and check every control exists on the device.
    pub fn resolve(file: MappingFile, device: &dyn Device) -> Result<Self> {
        let mut bindings = Vec::new();
        for (i, spec) in file.binds.iter().enumerate() {
            let ctx = || format!("binding #{} (control = {:?})", i + 1, spec.control);
            let expanded = resolve_spec(spec, device).with_context(ctx)?;
            bindings.extend(expanded);
        }
        if let Some(ring) = &file.feedback.page_ring {
            if !device.knows(ring) {
                bail!("feedback.page_ring: unknown control {ring:?}");
            }
        }
        for c in &file.lock.sequence {
            if !device.knows(c) {
                bail!("lock.sequence: unknown control {c:?}");
            }
        }
        for c in &file.keypad.chord {
            if !device.knows(c) {
                bail!("keypad.chord: unknown control {c:?}");
            }
        }
        if let Some(c) = &file.keypad.color {
            parse_color(c).context("keypad.color")?;
        }
        for c in &file.lock.colors {
            if parse_hex(c).is_none() {
                bail!("lock.colors: {c:?} is not a \"#rrggbb\" colour");
            }
        }
        Ok(Self { file, bindings })
    }
}

fn resolve_spec(spec: &BindSpec, device: &dyn Device) -> Result<Vec<Binding>> {
    let controls = expand(&spec.control)?;
    let when = match spec.when.as_deref().map(str::trim) {
        None | Some("") | Some("always") => Condition::Always,
        Some("fixture_selected") => Condition::FixtureSelected,
        Some("nothing_selected") => Condition::NothingSelected,
        Some("keypad") => Condition::Keypad,
        Some(other) => {
            bail!("unknown `when` {other:?} (use fixture_selected, nothing_selected or keypad)")
        }
    };
    let color = spec.color.as_ref().map(parse_color).transpose()?;
    let color_active = spec.color_active.as_ref().map(parse_color).transpose()?;

    let mut out = Vec::with_capacity(controls.len());
    for (k, control) in controls.iter().enumerate() {
        if !device.knows(control) {
            bail!("unknown control {control:?} on this device");
        }
        let action = parse_action(&spec.action, k, controls.len())?;
        out.push(Binding {
            control: control.clone(),
            label: spec.label.clone(),
            action,
            pickup: spec.pickup.unwrap_or(true),
            motor: spec.motor.unwrap_or(true) && device.is_motor(control),
            when,
            color,
            color_active,
            shift: spec.shift.unwrap_or(false),
        });
    }
    Ok(out)
}

/// `fader.1..3` -> [fader.1, fader.2, fader.3]. No range -> the name itself.
pub fn expand(s: &str) -> Result<Vec<String>> {
    match split_range(s) {
        Some((prefix, a, b, suffix)) if b >= a => {
            Ok((a..=b).map(|n| format!("{prefix}{n}{suffix}")).collect())
        }
        // Counting down, e.g. a column of side buttons listed bottom to top.
        Some((prefix, a, b, suffix)) => Ok((b..=a)
            .rev()
            .map(|n| format!("{prefix}{n}{suffix}"))
            .collect()),
        None if s.contains("..") => bail!("bad range in {s:?} (expected e.g. fader.1..10)"),
        None => Ok(vec![s.to_string()]),
    }
}

fn split_range(s: &str) -> Option<(&str, u32, u32, &str)> {
    let pos = s.find("..")?;
    let (left, right) = (&s[..pos], &s[pos + 2..]);
    let digits_l = left
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .count();
    let digits_r = right.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits_l == 0 || digits_r == 0 {
        return None;
    }
    let a = left[left.len() - digits_l..].parse().ok()?;
    let b = right[..digits_r].parse().ok()?;
    Some((&left[..left.len() - digits_l], a, b, &right[digits_r..]))
}

/// A number field: `3`, `"3"` or a range `"1..10"` (k-th element is used).
fn pick_num(v: &toml::Value, k: usize, n: usize, field: &str) -> Result<u32> {
    match v {
        toml::Value::Integer(i) if *i >= 0 => Ok(*i as u32),
        toml::Value::String(s) => {
            if let Some((prefix, a, b, suffix)) = split_range(s) {
                if !prefix.is_empty() || !suffix.is_empty() {
                    bail!("`{field}` range must be plain numbers, got {s:?}");
                }
                let len = (a.abs_diff(b) + 1) as usize;
                if len != n {
                    bail!("`{field}` range {s:?} has {len} values but the control range has {n}");
                }
                Ok(if b >= a { a + k as u32 } else { a - k as u32 })
            } else {
                s.trim()
                    .parse()
                    .map_err(|_| anyhow!("`{field}` must be a number or range, got {s:?}"))
            }
        }
        other => bail!("`{field}` must be a number or range, got {other}"),
    }
}

/// Display name for a pad-grid mode.
pub fn mode_name(mode: &str) -> &'static str {
    match mode {
        "cp" => "colour palettes",
        "keypad" => "programming",
        "fp" => "focus palettes",
        "bp" => "beam palettes",
        "ip" => "intensity palettes",
        "preset" => "presets",
        "pages" => "fader pages",
        "attrs" => "attributes",
        _ => "faders",
    }
}

/// Name used for a mode in mapping files.
fn mode_key(mode: &str) -> &'static str {
    match mode {
        "keypad" => "keypad",
        "cp" => "color_palettes",
        "fp" => "focus_palettes",
        "bp" => "beam_palettes",
        "ip" => "intensity_palettes",
        "preset" => "presets",
        "attrs" => "attributes",
        _ => "pages",
    }
}

/// Short names for common Eos parameters.
pub fn param_path(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "hue" => "color/hue".into(),
        "sat" | "saturation" => "color/sat".into(),
        "cct" | "ctc" => "ctc".into(),
        "color_wheel" | "colour_wheel" | "colorwheel" | "colourwheel" => "color_wheel".into(),
        "gobo_rotate" | "gobo_spin" | "gobo_index" => "gobo_rotate".into(),
        "intensity" => "intens".into(),
        other => other.to_string(),
    }
}

fn parse_action(v: &toml::Value, k: usize, n: usize) -> Result<Action> {
    if let toml::Value::String(s) = v {
        return match s.as_str() {
            "bank_up" => Ok(Action::BankUp),
            "bank_down" => Ok(Action::BankDown),
            "go" => Ok(Action::Key("go_0".into())),
            "stop" | "stop_back" => Ok(Action::Key("stop".into())),
            other => bail!("unknown action {other:?}"),
        };
    }
    let t = v
        .as_table()
        .ok_or_else(|| anyhow!("`action` must be a name or a table"))?;
    let kinds = [
        "fader", "bump", "key", "param", "sub", "macro", "osc", "cmd", "strip", "mode",
    ];
    let present: Vec<&str> = kinds
        .iter()
        .copied()
        .filter(|k| t.contains_key(*k))
        .collect();
    if present.len() != 1 {
        bail!("`action` needs exactly one of {kinds:?}, found {present:?}");
    }
    let allowed: &[&str] = match present[0] {
        "param" => &["param", "step"],
        "osc" => &["osc", "args"],
        "strip" => &["strip", "step", "steps"],
        "mode" => &["mode", "hold"],
        other => std::slice::from_ref(kinds.iter().find(|k| **k == other).unwrap()),
    };
    if let Some(extra) = t.keys().find(|key| !allowed.contains(&key.as_str())) {
        bail!("unexpected `{extra}` in a `{}` action", present[0]);
    }
    let s = |key: &str| -> Result<String> {
        t[key]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| anyhow!("`{key}` must be text"))
    };
    Ok(match present[0] {
        "fader" => Action::Fader(pick_num(&t["fader"], k, n, "fader")?),
        "bump" => Action::Bump(pick_num(&t["bump"], k, n, "bump")?),
        "sub" => Action::Sub(pick_num(&t["sub"], k, n, "sub")?),
        "macro" => Action::Macro(pick_num(&t["macro"], k, n, "macro")?),
        "key" => Action::Key(s("key")?),
        "cmd" => Action::Cmd(s("cmd")?),
        "mode" => {
            let name = s("mode")?;
            let mode = match name.trim().to_ascii_lowercase().replace([' ', '-'], "_").as_str() {
                "color_palettes" | "colour_palettes" | "cp" => "cp",
                "focus_palettes" | "fp" => "fp",
                "beam_palettes" | "bp" => "bp",
                "intensity_palettes" | "ip" => "ip",
                "presets" | "preset" => "preset",
                "pages" | "fader_pages" => "pages",
                "keypad" | "programming" | "numpad" => "keypad",
                "attributes" | "attrs" | "parameters" => "attrs",
                other => bail!("unknown mode {other:?} (color_palettes, focus_palettes, beam_palettes, intensity_palettes, presets, pages, keypad, attributes)"),
            };
            let hold = match t.get("hold") {
                None => false,
                Some(toml::Value::Boolean(b)) => *b,
                Some(other) => bail!("`hold` must be true or false, got {other}"),
            };
            Action::Mode {
                mode: mode.into(),
                hold,
            }
        }
        "strip" => {
            // `{ strip = 3 }` on a range of pads, bottom to top: pad k of n is step k+1.
            let int = |key: &str, default: usize| -> Result<u8> {
                match t.get(key) {
                    None => Ok(default.min(255) as u8),
                    Some(toml::Value::Integer(i)) if (1..=255).contains(i) => Ok(*i as u8),
                    Some(other) => bail!("`{key}` must be a whole number 1-255, got {other}"),
                }
            };
            let steps = int("steps", n.max(1))?;
            let step = int("step", k + 1)?.min(steps);
            Action::FaderStep {
                fader: pick_num(&t["strip"], k, n, "strip")?,
                step,
                steps,
            }
        }
        "param" => {
            let step = match t.get("step") {
                None => 0.015,
                Some(toml::Value::Float(f)) => *f as f32,
                Some(toml::Value::Integer(i)) => *i as f32,
                Some(other) => bail!("`step` must be a number, got {other}"),
            };
            Action::Param {
                path: param_path(&s("param")?),
                step,
            }
        }
        "osc" => {
            let addr = s("osc")?;
            if !addr.starts_with('/') {
                bail!("OSC address must start with '/', got {addr:?}");
            }
            let args = match t.get("args") {
                None => vec![],
                Some(toml::Value::Array(a)) => a.iter().map(osc_arg).collect::<Result<_>>()?,
                Some(other) => vec![osc_arg(other)?],
            };
            Action::Osc { addr, args }
        }
        _ => unreachable!(),
    })
}

fn osc_arg(v: &toml::Value) -> Result<OscType> {
    Ok(match v {
        toml::Value::Integer(i) => OscType::Int(*i as i32),
        toml::Value::Float(f) => OscType::Float(*f as f32),
        toml::Value::String(s) => OscType::String(s.clone()),
        toml::Value::Boolean(b) => OscType::Bool(*b),
        other => bail!("unsupported OSC argument {other}"),
    })
}

fn parse_color(v: &toml::Value) -> Result<u8> {
    match v {
        toml::Value::Integer(i) if (0..128).contains(i) => Ok(*i as u8),
        toml::Value::String(s) => palette::lookup(s).ok_or_else(|| anyhow!("unknown colour {s:?}")),
        other => bail!("colour must be 0-127 or a name, got {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{launchpad, xtouch_compact};

    #[test]
    fn keypad_number_pad_side() {
        // Launchpad: left, as written.
        let dev = launchpad::build(launchpad::Model::Mk2);
        let file = Mapping::parse(include_str!("../mappings/launchpad.eosmap")).unwrap();
        let m = Mapping::resolve(file, &dev).unwrap();
        let label = |pad: &str| m.keypad_binding(pad, 8).and_then(|b| b.label.clone());
        assert_eq!(label("pad.8.1").as_deref(), Some("7"));
        // The Fire: left by default, with blank spacer columns 7, 9 and 12. On
        // the right the first 6 columns (7 8 9 + @ +%) move to columns 11-16,
        // Chan..Highlight sit in 1-9 and the spacer after the number pad
        // block goes in column 10.
        let dev = crate::devices::akai_fire::Fire::new();
        let file = Mapping::parse(include_str!("../mappings/akai-fire.eosmap")).unwrap();
        let mut m = Mapping::resolve(file, &dev).unwrap();
        assert_eq!(m.file.keypad.side, KeypadSide::Left);
        m.file.keypad.side = KeypadSide::Right;
        let label =
            |m: &Mapping, pad: &str| m.keypad_binding(pad, 16).and_then(|b| b.label.clone());
        assert_eq!(label(&m, "pad.4.11").as_deref(), Some("7"));
        assert_eq!(label(&m, "pad.1.14").as_deref(), Some("Enter"));
        assert_eq!(label(&m, "pad.4.16").as_deref(), Some("+%"));
        assert_eq!(label(&m, "pad.4.1").as_deref(), Some("Chan"));
        assert!(label(&m, "pad.4.2").is_none(), "spacer after Chan");
        assert_eq!(label(&m, "pad.4.9").as_deref(), Some("Highlight"));
        assert!(
            label(&m, "pad.4.10").is_none(),
            "spacer before the number pad"
        );
        m.file.keypad.side = KeypadSide::Left;
        assert_eq!(label(&m, "pad.4.1").as_deref(), Some("7"));
        assert!(
            label(&m, "pad.4.7").is_none(),
            "spacer after the number pad"
        );
        assert_eq!(label(&m, "pad.4.8").as_deref(), Some("Chan"));
        assert_eq!(label(&m, "pad.4.16").as_deref(), Some("Highlight"));
    }

    #[test]
    fn ranges() {
        assert_eq!(
            expand("fader.1..3").unwrap(),
            vec!["fader.1", "fader.2", "fader.3"]
        );
        assert_eq!(expand("pad.1.1..2").unwrap(), vec!["pad.1.1", "pad.1.2"]);
        assert_eq!(expand("note.54").unwrap(), vec!["note.54"]);
        assert_eq!(
            expand("side.3..1").unwrap(),
            vec!["side.3", "side.2", "side.1"]
        );
    }

    #[test]
    fn default_xtouch_mapping_resolves() {
        let dev = xtouch_compact::build();
        let file = Mapping::parse(include_str!("../mappings/xtouch-compact.eosmap")).unwrap();
        let m = Mapping::resolve(file, &dev).unwrap();
        let find = |c: &str| m.bindings.iter().find(|b| b.control == c).unwrap();
        assert_eq!(find("fader.10").action, Action::Fader(10));
        assert!(find("fader.10").motor);
        assert_eq!(find("button.fader.9").action, Action::Bump(9));
        assert_eq!(find("note.13").action, Action::Bump(10));
        assert_eq!(find("note.54").action, Action::Key("go_0".into()));
        assert_eq!(
            find("encoder.top.3").action,
            Action::Param {
                path: "color/hue".into(),
                step: 0.02
            }
        );
        assert_eq!(find("encoder.top.3").when, Condition::FixtureSelected);
        assert_eq!(
            find("encoder.right.3").action,
            Action::Param {
                path: "pan".into(),
                step: 0.003
            }
        );
    }

    #[test]
    fn default_launchpad_mapping_resolves() {
        let dev = launchpad::build(launchpad::Model::X);
        let file = Mapping::parse(include_str!("../mappings/launchpad.eosmap")).unwrap();
        Mapping::resolve(file, &dev).unwrap();
    }

    #[test]
    fn round_trips_through_a_file() {
        let dev = xtouch_compact::build();
        let file = Mapping::parse(include_str!("../mappings/xtouch-compact.eosmap")).unwrap();
        let m = Mapping::resolve(file, &dev).unwrap();
        let text = toml::to_string_pretty(&m.to_file()).unwrap();
        let again = Mapping::resolve(Mapping::parse(&text).unwrap(), &dev).unwrap();
        assert_eq!(m.bindings.len(), again.bindings.len());
        for (a, b) in m.bindings.iter().zip(&again.bindings) {
            assert_eq!(a.control, b.control);
            assert_eq!(a.action, b.action);
            assert_eq!(a.when, b.when);
        }
    }

    #[test]
    fn errors_are_helpful() {
        let dev = xtouch_compact::build();
        let bad = r#"
            format = 1
            device = "xtouch-compact"
            [[bind]]
            control = "fader.1..3"
            action = { fader = "1..4" }
        "#;
        let err = Mapping::resolve(Mapping::parse(bad).unwrap(), &dev).unwrap_err();
        assert!(
            format!("{err:#}").contains("has 4 values but the control range has 3"),
            "{err:#}"
        );

        let bad = r#"
            format = 1
            device = "xtouch-compact"
            [[bind]]
            control = "knob.99"
            action = "go"
        "#;
        let err = Mapping::resolve(Mapping::parse(bad).unwrap(), &dev).unwrap_err();
        assert!(format!("{err:#}").contains("unknown control"), "{err:#}");
    }
}
