//! Akai Professional Fire.
//!
//! MIDI layout from SEGGER's "Decoding the Akai Fire MIDI implementation":
//! - Pads: notes 54-117, four rows of 16, top row first. Their LEDs are RGB
//!   only, over SysEx `F0 47 7F 43 65 <len hi> <len lo> (<pad> <r> <g> <b>)... F7`
//!   with pad 0 = top left and colours 0-127.
//! - Knobs Volume/Pan/Filter/Resonance: CC 16-19, Select: CC 118. Relative:
//!   1-63 clockwise, 127 downwards anticlockwise. Touching a knob sends note 16-19,
//!   pushing Select sends note 25.
//! - Buttons send notes; their LEDs take a CC with the same number,
//!   0 = off, 1 = dull, 2 = bright (some buttons have more colours).
//!
//! Controls are named `pad.<row>.<col>` (row 1 = bottom, as on the Launchpad),
//! `knob.1..4`, `knob.select` and `button.<name>`.

use super::{
    palette, ControlEvent, CtlKind, Device, DeviceInfo, Feedback, Light, MidiAddr, TableDevice,
};

pub const ROWS: u8 = 4;
pub const COLS: u8 = 16;

const BUTTONS: &[(&str, u8)] = &[
    ("button.bank", 26),
    ("button.pattern_up", 31),
    ("button.pattern_down", 32),
    ("button.browser", 33),
    ("button.grid_left", 34),
    ("button.grid_right", 35),
    ("button.solo.1", 36),
    ("button.solo.2", 37),
    ("button.solo.3", 38),
    ("button.solo.4", 39),
    ("button.step", 44),
    ("button.note", 45),
    ("button.drum", 46),
    ("button.perform", 47),
    ("button.shift", 48),
    ("button.alt", 49),
    ("button.pattern", 50),
    ("button.play", 51),
    ("button.stop", 52),
    ("button.rec", 53),
];

pub fn info() -> DeviceInfo {
    DeviceInfo {
        id: "akai-fire",
        name: "Akai Fire",
        port_hints: &["fl studio fire", "akai fire", "fire"],
        port_avoid: &[],
        default_mapping: include_str!("../../mappings/akai-fire.eosmap"),
        build: || Box::new(Fire::new()),
        grid: Some((ROWS, COLS)),
    }
}

/// SysEx pad index (0 = top left) for `pad.<row>.<col>`.
fn pad_index(control: &str) -> Option<u8> {
    let (r, c) = control.strip_prefix("pad.")?.split_once('.')?;
    let (r, c): (u8, u8) = (r.parse().ok()?, c.parse().ok()?);
    ((1..=ROWS).contains(&r) && (1..=COLS).contains(&c)).then(|| (ROWS - r) * COLS + (c - 1))
}

/// One SysEx message setting pads to RGB (0-255 in, 0-127 out).
fn pads_sysex(pads: &[(u8, [u8; 3])]) -> Vec<u8> {
    let len = pads.len() * 4;
    let mut m = vec![
        0xF0,
        0x47,
        0x7F,
        0x43,
        0x65,
        (len >> 7) as u8 & 0x7F,
        len as u8 & 0x7F,
    ];
    for (i, c) in pads {
        m.extend([*i, c[0] >> 1, c[1] >> 1, c[2] >> 1]);
    }
    m.push(0xF7);
    m
}

pub struct Fire {
    table: TableDevice,
}

impl Fire {
    pub fn new() -> Self {
        let mut t = TableDevice::new(0);
        t.grid = Some((ROWS, COLS));
        for r in 1..=ROWS {
            for c in 1..=COLS {
                let note = 54 + (ROWS - r) * COLS + (c - 1);
                t.add(
                    format!("pad.{r}.{c}"),
                    MidiAddr::Note(note),
                    CtlKind::Button,
                );
            }
        }
        for n in 1..=4u8 {
            t.add_input_only(format!("knob.{n}"), MidiAddr::Cc(15 + n), CtlKind::Relative);
            t.add_input_only(
                format!("knob.{n}.touch"),
                MidiAddr::Note(15 + n),
                CtlKind::Button,
            );
        }
        t.add_input_only("knob.select", MidiAddr::Cc(118), CtlKind::Relative);
        t.add_input_only("button.select", MidiAddr::Note(25), CtlKind::Button);
        for (name, n) in BUTTONS {
            t.add(*name, MidiAddr::Note(*n), CtlKind::Button);
        }
        Self { table: t }
    }

    fn all_dark() -> Vec<Vec<u8>> {
        let pads: Vec<(u8, [u8; 3])> = (0..ROWS * COLS).map(|i| (i, [0, 0, 0])).collect();
        vec![vec![0xB0, 0x7F, 0x00], pads_sysex(&pads)]
    }
}

impl Default for Fire {
    fn default() -> Self {
        Self::new()
    }
}

impl Device for Fire {
    fn decode(&mut self, msg: &[u8]) -> Option<ControlEvent> {
        self.table.decode(msg)
    }

    fn encode(&self, fb: &Feedback) -> Vec<Vec<u8>> {
        if let Some(i) = pad_index(&fb.control) {
            let c = match fb.value {
                0 => [0, 0, 0],
                v => palette::rgb(v).unwrap_or([200, 200, 200]),
            };
            return vec![pads_sysex(&[(i, c)])];
        }
        if let Some((_, n)) = BUTTONS.iter().find(|(b, _)| *b == fb.control) {
            return vec![vec![0xB0, *n, button_led(&fb.control, fb.value)]];
        }
        vec![]
    }

    fn encode_rgb(&self, leds: &[(String, [u8; 3])]) -> Vec<Vec<u8>> {
        let pads: Vec<(u8, [u8; 3])> = leds
            .iter()
            .filter_map(|(c, rgb)| Some((pad_index(c)?, *rgb)))
            .collect();
        if pads.is_empty() {
            vec![]
        } else {
            vec![pads_sysex(&pads)]
        }
    }

    fn init_messages(&self) -> Vec<Vec<u8>> {
        Self::all_dark()
    }

    fn shutdown_messages(&self) -> Vec<Vec<u8>> {
        Self::all_dark()
    }

    fn knows(&self, control: &str) -> bool {
        self.table.knows(control)
    }

    fn is_motor(&self, _control: &str) -> bool {
        false
    }

    fn grid(&self) -> Option<(u8, u8)> {
        Some((ROWS, COLS))
    }

    /// The four lights by the BANK button: Channel = faders, Mixer = keypad,
    /// User 1 = palettes / presets, User 2 = fader page overview.
    fn status_lights(&self) -> usize {
        4
    }
    /// The four lights between the mute buttons and the pads: CC 0x28-0x2B,
    /// 0 off, 1 dull red, 2 dull green, 3 red, 4 green (SEGGER, part 2).
    fn encode_light(&self, i: usize, light: Light) -> Vec<Vec<u8>> {
        if i >= 4 {
            return vec![];
        }
        let v = match light {
            Light::Off => 0,
            Light::DullRed => 1,
            Light::DullGreen => 2,
            Light::Red => 3,
            Light::Green => 4,
        };
        vec![vec![0xB0, 0x28 + i as u8, v]]
    }
    /// Mode lights, CC 0x1B: 0 Channel, 1 Mixer, 2 User 1, 3 User 2 (checked
    /// on Scott's Fire). Faders light Mixer, the keypad User 1, and palettes
    /// and the page overview User 2; Channel stays off (Scott's choice).
    fn encode_mode(&self, mode: &str) -> Vec<Vec<u8>> {
        let led = match mode {
            "" => 1,
            "keypad" | "attrs" => 2,
            _ => 3,
        };
        vec![vec![0xB0, 0x1B, led]]
    }
    fn has_screen(&self) -> bool {
        true
    }

    fn encode_screen(&self, px: &[u8]) -> Vec<Vec<u8>> {
        vec![oled_sysex(px)]
    }
}

/// Bit positions inside each 8 x 7 block of the OLED's bitmap (SEGGER's table).
const OLED_BITS: [[u8; 7]; 8] = [
    [13, 19, 25, 31, 37, 43, 49],
    [0, 20, 26, 32, 38, 44, 50],
    [1, 7, 27, 33, 39, 45, 51],
    [2, 8, 14, 34, 40, 46, 52],
    [3, 9, 15, 21, 41, 47, 53],
    [4, 10, 16, 22, 28, 48, 54],
    [5, 11, 17, 23, 29, 35, 55],
    [6, 12, 18, 24, 30, 36, 42],
];

/// The whole 128 x 64 screen as one SysEx message.
/// What a button's LED can show (SEGGER's "Decoding the Akai Fire", part 2).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Led {
    /// One colour: 0 off, 1 dull, 2 bright.
    Single,
    /// 1 dull yellow, 2 dull green, 3 bright yellow, 4 bright green.
    YellowGreen,
    /// 1 dull yellow, 2 dull red, 3 bright yellow, 4 bright red.
    YellowRed,
}

fn led_kind(control: &str) -> Led {
    match control {
        "button.play" | "button.pattern" => Led::YellowGreen,
        "button.step" | "button.note" | "button.drum" | "button.perform" | "button.shift"
        | "button.rec" => Led::YellowRed,
        _ => Led::Single,
    }
}

/// A palette colour on a button. Any colour glows dull in its hue (where the
/// LED has a choice); white lights it bright in its main hue (green for PLAY,
/// yellow for PATTERN, red for the others); green / red names pick that hue.
fn button_led(control: &str, value: u8) -> u8 {
    if value == 0 {
        return 0;
    }
    let name = palette::NAMED
        .iter()
        .find(|(_, v)| *v == value)
        .map_or("", |(n, _)| *n);
    let bright = matches!(name, "white" | "cool_white");
    let greenish = matches!(name, "green" | "lime" | "dark_green" | "cyan");
    let redish = matches!(
        name,
        "red" | "dim_red" | "orange" | "deep_orange" | "pink" | "magenta"
    );
    match led_kind(control) {
        Led::Single => 1 + bright as u8,
        Led::YellowGreen => {
            let green = if bright {
                control == "button.play"
            } else {
                greenish
            };
            match (green, bright) {
                (false, false) => 1,
                (true, false) => 2,
                (false, true) => 3,
                (true, true) => 4,
            }
        }
        Led::YellowRed => {
            let red = bright || redish;
            match (red, bright) {
                (false, false) => 1,
                (true, false) => 2,
                (false, true) => 3,
                (true, true) => 4,
            }
        }
    }
}

pub fn oled_sysex(px: &[u8]) -> Vec<u8> {
    use crate::screen::{H, W};
    // 4 window bytes (bands 0-7, columns 0-127), then 7-bit packed pixels.
    let mut data = vec![0u8; 1175];
    data[..4].copy_from_slice(&[0x00, 0x07, 0x00, 0x7F]);
    for y in 0..H {
        for x in 0..W {
            if px.get(y * W + x).copied().unwrap_or(0) == 0 {
                continue;
            }
            // Unwind the 8 bands into one 1024 x 8 strip.
            let (sx, sy) = (x + W * (y / 8), y % 8);
            let bit = OLED_BITS[sy][sx % 7] as usize;
            let i = 4 + (sx / 7) * 8 + bit / 7;
            if let Some(b) = data.get_mut(i) {
                *b |= 1 << (bit % 7);
            }
        }
    }
    let len = data.len();
    let mut m = vec![
        0xF0,
        0x47,
        0x7F,
        0x43,
        0x0E,
        (len >> 7) as u8 & 0x7F,
        len as u8 & 0x7F,
    ];
    m.extend(data);
    m.push(0xF7);
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::EventKind;

    #[test]
    fn pads_knobs_buttons() {
        let mut d = Fire::new();
        let ev = d.decode(&[0x90, 54, 100]).unwrap();
        assert_eq!(ev.control, "pad.4.1");
        let ev = d.decode(&[0x90, 117, 100]).unwrap();
        assert_eq!(ev.control, "pad.1.16");
        let ev = d.decode(&[0xB0, 16, 0x7F]).unwrap();
        assert_eq!(
            (ev.control.as_str(), ev.kind),
            ("knob.1", EventKind::Turn(-1))
        );
        let ev = d.decode(&[0xB0, 118, 3]).unwrap();
        assert_eq!(ev.kind, EventKind::Turn(3));
        let ev = d.decode(&[0x90, 51, 127]).unwrap();
        assert_eq!(
            (ev.control.as_str(), ev.kind),
            ("button.play", EventKind::Press)
        );
    }

    #[test]
    fn oled_packing() {
        let mut px = vec![0u8; 128 * 64];
        px[0] = 1; // top-left pixel -> byte 5 (after the 4 window bytes), bit 6
        let m = oled_sysex(&px);
        assert_eq!(&m[..7], &[0xF0, 0x47, 0x7F, 0x43, 0x0E, 0x09, 0x17]); // 1175
        assert_eq!(m[7 + 5], 0x40);
        assert_eq!(*m.last().unwrap(), 0xF7);
        assert!(m[1..m.len() - 1].iter().all(|b| *b < 0x80));
        // Every pixel lands inside the buffer.
        let all = oled_sysex(&vec![1u8; 128 * 64]);
        assert_eq!(all.len(), m.len());
    }

    #[test]
    fn pad_and_button_leds() {
        let d = Fire::new();
        let m = d.encode(&Feedback {
            control: "pad.1.1".into(),
            value: palette::RED,
        });
        assert_eq!(
            m,
            vec![vec![
                0xF0, 0x47, 0x7F, 0x43, 0x65, 0, 4, 48, 127, 20, 20, 0xF7
            ]]
        );
        let m = d.encode(&Feedback {
            control: "button.play".into(),
            value: 3,
        });
        assert_eq!(m, vec![vec![0xB0, 51, 4]], "white = bright green on PLAY");
        let led = |c: &str, v: u8| {
            d.encode(&Feedback {
                control: c.into(),
                value: v,
            })[0][2]
        };
        assert_eq!(
            led("button.play", palette::lookup("green").unwrap()),
            2,
            "dull green"
        );
        assert_eq!(
            led("button.play", palette::lookup("dark_green").unwrap()),
            2
        );
        assert_eq!(led("button.pattern", palette::lookup("yellow").unwrap()), 1);
        assert_eq!(led("button.pattern", 3), 3, "bright yellow");
        assert_eq!(
            led("button.step", palette::lookup("red").unwrap()),
            2,
            "dull red"
        );
        assert_eq!(led("button.step", 3), 4, "bright red");
        assert_eq!(led("button.solo.1", palette::lookup("green").unwrap()), 1);
        assert_eq!(led("button.solo.1", 3), 2);
        assert_eq!(led("button.stop", 0), 0);
        let full = Fire::all_dark();
        assert_eq!(&full[1][5..7], &[0x02, 0x00]); // 64 pads x 4 bytes = 256
    }
}
