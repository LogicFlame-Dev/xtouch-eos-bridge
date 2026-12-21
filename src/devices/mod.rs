//! Hardware drivers.
//!
//! A driver turns raw MIDI from the surface into named [`ControlEvent`]s and
//! turns [`Feedback`] (motor positions, LED rings, pad colours) back into MIDI.
//! Drivers know nothing about Eos: that is the mapping engine's job.
//!
//! Most surfaces are fully described by a table of named controls, so they use
//! [`TableDevice`]. A surface that needs special handling (for example the
//! Akai Fire's OLED) can implement [`Device`] directly.

pub mod akai_fire;
pub mod launchpad;
pub mod palette;
pub mod xtouch_compact;

use std::collections::HashMap;

/// What a physical control sends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EventKind {
    /// Absolute position, 0..1 (faders, absolute knobs).
    Absolute(f32),
    /// Raw 0..127 value from an endless encoder; the engine works out the delta.
    Encoder(u8),
    /// Relative encoder: signed ticks (+ clockwise).
    Turn(i32),
    Press,
    Release,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControlEvent {
    pub control: String,
    pub kind: EventKind,
}

/// What a two-colour status light is showing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Light {
    #[default]
    Off,
    DullRed,
    DullGreen,
    Red,
    Green,
}

/// A value to show on the surface: a motor position, ring position or colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Feedback {
    pub control: String,
    pub value: u8,
}

pub trait Device: Send {
    /// Decode one incoming MIDI message.
    fn decode(&mut self, msg: &[u8]) -> Option<ControlEvent>;
    /// Encode feedback for a control. Empty if the control can't show anything.
    fn encode(&self, fb: &Feedback) -> Vec<Vec<u8>>;
    /// Messages to send right after the ports open (mode switches, LEDs).
    fn init_messages(&self) -> Vec<Vec<u8>>;
    /// Messages to send before closing (clear LEDs, leave programmer mode).
    fn shutdown_messages(&self) -> Vec<Vec<u8>>;
    /// Whether a control name exists on this device (used to validate mappings).
    fn knows(&self, control: &str) -> bool;
    /// True if the control is a motorised fader that should follow Eos.
    fn is_motor(&self, control: &str) -> bool;
    /// Set full RGB colours (0-255 each). Empty if the surface can't.
    fn encode_rgb(&self, _leds: &[(String, [u8; 3])]) -> Vec<Vec<u8>> {
        vec![]
    }
    /// Pad grid size (rows, columns), for surfaces with one. Pads are named
    /// `pad.<row>.<col>`, row 1 at the bottom.
    fn grid(&self) -> Option<(u8, u8)> {
        None
    }
    /// True if the surface has a status screen (see `crate::screen`).
    fn has_screen(&self) -> bool {
        false
    }
    /// How many status lights the surface has (see `MappingFile::lights`).
    fn status_lights(&self) -> usize {
        0
    }
    /// Set status light `i` (0 = top).
    fn encode_light(&self, _i: usize, _light: Light) -> Vec<Vec<u8>> {
        vec![]
    }
    /// Show which pad mode is on, on surfaces with mode lights.
    fn encode_mode(&self, _mode: &str) -> Vec<Vec<u8>> {
        vec![]
    }
    /// Show a 128 x 64 one-bit picture (one byte per pixel) on the screen.
    fn encode_screen(&self, _px: &[u8]) -> Vec<Vec<u8>> {
        vec![]
    }
}

/// How a surface takes RGB colours over SysEx.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RgbSysex {
    /// Launchpad MK2: `F0 00 20 29 02 18 0B (<led> <r> <g> <b>)... F7`, 0-63.
    Mk2,
    /// Launchpad X / Mini MK3 / Pro MK3: `F0 00 20 29 02 <id> 03 (03 <led> <r> <g> <b>)... F7`, 0-127.
    Mk3(u8),
}

/// Static description of a supported surface, shown in the startup menu.
pub struct DeviceInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// Case-insensitive substrings that identify the surface's MIDI ports.
    pub port_hints: &'static [&'static str],
    /// Substrings of ports to avoid when several match (e.g. Launchpad "DAW" ports).
    pub port_avoid: &'static [&'static str],
    pub default_mapping: &'static str,
    pub build: fn() -> Box<dyn Device>,
    /// Pad grid (rows, columns), if the surface has one.
    pub grid: Option<(u8, u8)>,
}

pub fn registry() -> Vec<DeviceInfo> {
    vec![
        xtouch_compact::info(),
        launchpad::info(launchpad::Model::Mk2),
        launchpad::info(launchpad::Model::X),
        launchpad::info(launchpad::Model::MiniMk3),
        launchpad::info(launchpad::Model::ProMk3),
        akai_fire::info(),
    ]
}

/// Surfaces that are planned but not built yet; listed in the menu for visibility.
pub const COMING_SOON: &[&str] = &[];

pub fn find(id: &str) -> Option<DeviceInfo> {
    registry()
        .into_iter()
        .find(|d| d.id.eq_ignore_ascii_case(id))
}

// ---------------------------------------------------------------------------
// Table-driven device
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MidiAddr {
    Cc(u8),
    Note(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtlKind {
    /// Absolute control. `motor` = it moves when we send it a value.
    Fader {
        motor: bool,
    },
    /// Endless encoder. It may have an LED ring that accepts a value.
    Encoder,
    /// Endless encoder sending signed 7-bit steps (1-63 clockwise, 127-65 back).
    Relative,
    Button,
}

#[derive(Debug, Clone)]
pub struct Ctl {
    pub addr: MidiAddr,
    pub kind: CtlKind,
    /// False for controls that can't be sent a value (e.g. the X-Touch's layer B,
    /// whose CC numbers mean something else when sent back to the surface).
    pub feedback: bool,
}

pub struct TableDevice {
    by_name: HashMap<String, Ctl>,
    by_addr: HashMap<MidiAddr, String>,
    /// Zero-based MIDI channel used for output.
    out_channel: u8,
    init: Vec<Vec<u8>>,
    shutdown: Vec<Vec<u8>>,
    pub rgb: Option<RgbSysex>,
    pub grid: Option<(u8, u8)>,
}

impl TableDevice {
    pub fn new(out_channel: u8) -> Self {
        Self {
            by_name: HashMap::new(),
            by_addr: HashMap::new(),
            out_channel,
            init: vec![],
            shutdown: vec![],
            rgb: None,
            grid: None,
        }
    }

    pub fn add(&mut self, name: impl Into<String>, addr: MidiAddr, kind: CtlKind) {
        let name = name.into();
        self.by_addr.insert(addr, name.clone());
        self.by_name.insert(
            name,
            Ctl {
                addr,
                kind,
                feedback: true,
            },
        );
    }

    /// A control that only sends: feedback for it is dropped.
    pub fn add_input_only(&mut self, name: impl Into<String>, addr: MidiAddr, kind: CtlKind) {
        let name = name.into();
        self.by_addr.insert(addr, name.clone());
        self.by_name.insert(
            name,
            Ctl {
                addr,
                kind,
                feedback: false,
            },
        );
    }

    pub fn on_init(&mut self, msg: Vec<u8>) {
        self.init.push(msg);
    }

    pub fn on_shutdown(&mut self, msg: Vec<u8>) {
        self.shutdown.push(msg);
    }

    pub fn controls(&self) -> impl Iterator<Item = (&String, &Ctl)> {
        self.by_name.iter()
    }

    /// Resolve a control name, including the generic `cc.N` / `note.N` forms.
    fn resolve(&self, name: &str) -> Option<MidiAddr> {
        if let Some(c) = self.by_name.get(name) {
            return Some(c.addr);
        }
        parse_generic(name)
    }
}

/// `cc.N` and `note.N` let a mapping use any control, even ones the table doesn't name.
pub fn parse_generic(name: &str) -> Option<MidiAddr> {
    if let Some(n) = name.strip_prefix("cc.") {
        return n.parse::<u8>().ok().filter(|n| *n < 128).map(MidiAddr::Cc);
    }
    if let Some(n) = name.strip_prefix("note.") {
        return n
            .parse::<u8>()
            .ok()
            .filter(|n| *n < 128)
            .map(MidiAddr::Note);
    }
    None
}

impl Device for TableDevice {
    fn decode(&mut self, msg: &[u8]) -> Option<ControlEvent> {
        let (&status, rest) = msg.split_first()?;
        let kind_nibble = status & 0xF0;
        let (d1, d2) = (*rest.first()?, *rest.get(1).unwrap_or(&0));
        let (addr, pressed) = match kind_nibble {
            0xB0 => (MidiAddr::Cc(d1), d2 > 0),
            0x90 => (MidiAddr::Note(d1), d2 > 0),
            0x80 => (MidiAddr::Note(d1), false),
            // Program change: some surfaces send one when you switch layer/preset.
            0xC0 => {
                return Some(ControlEvent {
                    control: format!("program.{d1}"),
                    kind: EventKind::Press,
                })
            }
            _ => return None,
        };
        let (name, kind) = match self.by_addr.get(&addr) {
            Some(name) => (name.clone(), self.by_name[name].kind),
            None => match addr {
                // Unnamed CCs behave like absolute controls, unnamed notes like buttons.
                MidiAddr::Cc(n) => (format!("cc.{n}"), CtlKind::Fader { motor: false }),
                MidiAddr::Note(n) => (format!("note.{n}"), CtlKind::Button),
            },
        };
        let kind = match kind {
            CtlKind::Fader { .. } => EventKind::Absolute(d2 as f32 / 127.0),
            CtlKind::Encoder => EventKind::Encoder(d2),
            CtlKind::Relative => EventKind::Turn(if d2 < 64 { d2 as i32 } else { d2 as i32 - 128 }),
            CtlKind::Button => {
                if pressed {
                    EventKind::Press
                } else {
                    EventKind::Release
                }
            }
        };
        Some(ControlEvent {
            control: name,
            kind,
        })
    }

    fn encode(&self, fb: &Feedback) -> Vec<Vec<u8>> {
        if self.by_name.get(&fb.control).is_some_and(|c| !c.feedback) {
            return vec![];
        }
        let Some(addr) = self.resolve(&fb.control) else {
            return vec![];
        };
        let v = fb.value.min(127);
        match addr {
            MidiAddr::Cc(n) => vec![vec![0xB0 | self.out_channel, n, v]],
            MidiAddr::Note(n) => vec![vec![0x90 | self.out_channel, n, v]],
        }
    }

    fn init_messages(&self) -> Vec<Vec<u8>> {
        self.init.clone()
    }

    fn shutdown_messages(&self) -> Vec<Vec<u8>> {
        self.shutdown.clone()
    }

    fn knows(&self, control: &str) -> bool {
        self.by_name.contains_key(control) || parse_generic(control).is_some()
    }

    fn grid(&self) -> Option<(u8, u8)> {
        self.grid
    }

    fn encode_rgb(&self, leds: &[(String, [u8; 3])]) -> Vec<Vec<u8>> {
        let Some(fmt) = self.rgb else {
            return vec![];
        };
        let addrs: Vec<(u8, [u8; 3])> = leds
            .iter()
            .filter_map(|(name, c)| match self.resolve(name)? {
                MidiAddr::Note(n) | MidiAddr::Cc(n) => Some((n, *c)),
            })
            .collect();
        addrs
            .chunks(40)
            .map(|chunk| {
                let mut m = match fmt {
                    RgbSysex::Mk2 => vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x18, 0x0B],
                    RgbSysex::Mk3(id) => vec![0xF0, 0x00, 0x20, 0x29, 0x02, id, 0x03],
                };
                for (led, c) in chunk {
                    match fmt {
                        RgbSysex::Mk2 => m.extend([*led, c[0] >> 2, c[1] >> 2, c[2] >> 2]),
                        RgbSysex::Mk3(_) => m.extend([0x03, *led, c[0] >> 1, c[1] >> 1, c[2] >> 1]),
                    }
                }
                m.push(0xF7);
                m
            })
            .collect()
    }

    fn is_motor(&self, control: &str) -> bool {
        matches!(
            self.by_name.get(control),
            Some(Ctl {
                kind: CtlKind::Fader { motor: true },
                ..
            })
        )
    }
}
