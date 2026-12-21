//! Pad-grid modes (Launchpad): the grid can show palettes or presets to fire,
//! or an overview of fader pages, instead of the virtual faders.

use std::time::{Duration, Instant};

use super::{lock, Core, LogKind};
use crate::devices::{palette, ControlEvent, EventKind};
use crate::eos::{cmd, EosEvent};
use crate::mapping::Action;

/// Fader pages shown in the overview (one per pad).
pub const PAGES: u32 = 64;
/// Fader bank the page scan uses, so the bank the surface plays is never moved.
const SCAN_BANK: u32 = 2;
/// How long to wait for Eos to send a page's fader labels.
const SCAN_STEP: Duration = Duration::from_millis(150);
/// Don't rescan pages more often than this.
const RESCAN_AFTER: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct PageScan {
    pub page: u32,
    pub due: Instant,
    pub found: bool,
}

/// Pad `pad.<row>.<col>` -> position in reading order (top-left = 0) on a
/// grid of `rows` x `cols` (row 1 at the bottom).
pub fn pad_slot_in(control: &str, (rows, cols): (u8, u8)) -> Option<u32> {
    let rest = control.strip_prefix("pad.")?;
    let (r, c) = rest.split_once('.')?;
    let (r, c): (u32, u32) = (r.parse().ok()?, c.parse().ok()?);
    let (rows, cols) = (rows as u32, cols as u32);
    ((1..=rows).contains(&r) && (1..=cols).contains(&c)).then(|| (rows - r) * cols + (c - 1))
}

/// The same on the Launchpad's 8 x 8 grid.
#[cfg(test)]
pub fn pad_slot(control: &str) -> Option<u32> {
    pad_slot_in(control, (8, 8))
}

/// The pad at a slot on a grid.
pub fn slot_pad(slot: u32, (rows, cols): (u8, u8)) -> String {
    let cols = cols as u32;
    format!("pad.{}.{}", rows as u32 - slot / cols, slot % cols + 1)
}

/// A colour for a colour palette, guessed from its label.
pub fn colour_for_label(label: &str) -> u8 {
    let l = label.to_ascii_lowercase();
    let pick = [
        (&["uv", "congo", "violet", "purple", "lavender"][..], 48u8),
        (&["magenta", "pink", "rose"][..], 53),
        (&["amber", "gold"][..], 96),
        (&["orange"][..], 9),
        (&["yellow"][..], 13),
        (&["lime"][..], 16),
        (&["green"][..], 17),
        (&["cyan", "teal", "aqua", "turquoise"][..], 90),
        (&["blue", "navy"][..], 45),
        (&["red"][..], 5),
        (&["warm"][..], 96),
        (&["white", "open", "cto", "ctb", "cool"][..], 3),
    ];
    pick.iter()
        .find(|(words, _)| words.iter().any(|w| l.contains(w)))
        .map(|(_, c)| *c)
        .unwrap_or(
            palette::NAMED
                .iter()
                .find(|(n, _)| *n == "white")
                .map(|(_, v)| *v)
                .unwrap_or(3),
        )
}

/// Knobs the attributes page drives.
const ATTR_KNOBS: usize = 4;
/// Softkeys on the attributes page (Eos has 6 on each of 2 pages).
const SOFTKEYS: u32 = 12;

/// What a pad does on the attributes page: the top rows are the selection's
/// attributes, the bottom row Eos's softkeys with More SK in the corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AttrPad {
    /// The n-th attribute (in Eos's encoder order).
    Wheel(usize),
    Softkey(u32),
    MoreSk,
    Blank,
}

pub fn attr_pad(slot: u32, (rows, cols): (u8, u8)) -> AttrPad {
    let (rows, cols) = (rows as u32, cols as u32);
    let bottom = (rows - 1) * cols;
    if slot < bottom {
        return AttrPad::Wheel(slot as usize);
    }
    let col = slot - bottom;
    if col == cols - 1 {
        AttrPad::MoreSk
    } else if col < SOFTKEYS.min(cols - 2) {
        AttrPad::Softkey(col + 1)
    } else {
        AttrPad::Blank
    }
}

/// A colour for an Eos attribute, by its family (intensity, focus, colour,
/// image, beam, shutter), guessed from the encoder name Eos shows.
pub fn attr_colour(name: &str) -> u8 {
    let l = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    if has(&["intens"]) {
        13 // yellow
    } else if has(&["gobo", "prism", "anim", "effect", "fx"]) {
        17 // green
    } else if has(&["shutter", "strobe", "blade", "angle", "frame", "thrust"]) {
        9 // orange
    } else if has(&["pan", "tilt", "pos"]) {
        45 // blue
    } else if has(&[
        "red", "green", "blue", "white", "amber", "cyan", "magenta", "yellow", "hue", "sat",
        "color", "colour", "ct", "lime", "indigo", "uv", "mint",
    ]) {
        53 // magenta
    } else {
        90 // cyan: zoom, edge, iris, frost and the rest of the beam
    }
}

fn kind_colour(kind: &str) -> u8 {
    match kind {
        "fp" => 36,
        "bp" => 90,
        "ip" => 13,
        _ => 17, // presets
    }
}

impl Core {
    /// The keypad chord: once every button in `[keypad] chord` is held, toggle
    /// the keypad. The chord's own buttons may have done their usual job on the
    /// way (e.g. a palette mode), so the mode from before the chord started is
    /// what decides whether the keypad goes on or off.
    pub(super) fn keypad_chord(&mut self, ev: &ControlEvent, now: Instant) -> bool {
        let chord = &self.mapping.file.keypad.chord;
        if chord.len() < 2 || !chord.contains(&ev.control) {
            return false;
        }
        match ev.kind {
            EventKind::Press => {
                if !chord.iter().any(|c| self.held.contains(c)) {
                    self.chord_prev = Some(self.pad_mode.clone());
                }
                self.held.insert(ev.control.clone());
                if chord.iter().all(|c| self.held.contains(c)) {
                    let before = self.chord_prev.take().unwrap_or_default();
                    let next = if before == "keypad" {
                        String::new()
                    } else {
                        "keypad".into()
                    };
                    self.set_mode(next, now);
                    self.draw_mode_buttons();
                    return true;
                }
                false
            }
            EventKind::Release => {
                self.held.remove(&ev.control);
                // Releasing the rest of a finished chord does nothing else.
                self.chord_prev.is_none() && chord.iter().any(|c| self.held.contains(c))
            }
            _ => false,
        }
    }

    pub(super) fn mode_active(&self) -> bool {
        !self.pad_mode.is_empty()
    }

    /// A pad pressed while a mode is showing. Returns true if the mode handled it.
    pub(super) fn mode_pad(&mut self, control: &str, press: bool, now: Instant) -> bool {
        if !self.mode_active() || self.pad_mode == "keypad" {
            return false; // the keypad's pads are ordinary bindings
        }
        let grid = self.device.grid().unwrap_or((8, 8));
        let Some(slot) = pad_slot_in(control, grid) else {
            return false;
        };
        if !press {
            return true;
        }
        if self.pad_mode == "attrs" {
            match attr_pad(slot, grid) {
                // Tap an attribute: it goes on knob 1, the next three on knobs 2-4.
                AttrPad::Wheel(pos) => {
                    if let Some(&index) = self.wheels.keys().nth(pos) {
                        self.attr_first = Some(index);
                        let name = self.wheels[&index].0.clone();
                        self.log(LogKind::Event, format!("Knobs: {name} and on"));
                    }
                }
                AttrPad::Softkey(n) => {
                    self.osc(cmd::softkey(n, true));
                    self.osc(cmd::softkey(n, false));
                    let label = self.softkeys.get(&n).cloned().unwrap_or_default();
                    self.log(LogKind::Event, format!("Softkey {n} {label}"));
                }
                AttrPad::MoreSk => {
                    self.osc(cmd::key("more_softkeys"));
                    self.log(LogKind::Event, "More SK");
                }
                AttrPad::Blank => {}
            }
        } else if self.pad_mode == "pages" {
            let page = slot + 1;
            let (bank, count) = (self.bank(), self.mapping.file.fader_bank.count);
            self.osc(cmd::fader_bank_page(bank, page, count));
            self.page = page as i32;
            self.page_ring();
            let delay = Duration::from_millis(self.mapping.file.behaviour.page_sync_delay_ms);
            self.page_sync_due = Some(now + delay);
            lock(&self.status).page = self.page;
            self.log(LogKind::Event, format!("Fader page {page}"));
        } else {
            let kind = self.pad_mode.clone();
            let entry = self.palettes.get(&kind).and_then(|l| l.get(&slot)).cloned();
            if let Some((number, label)) = entry {
                self.osc(cmd::palette_fire(&kind, &number));
                let name = if label.is_empty() {
                    String::new()
                } else {
                    format!(" {label}")
                };
                self.log(
                    LogKind::Event,
                    format!("{} {number}{name}", crate::mapping::mode_name(&kind)),
                );
            }
        }
        self.draw_mode();
        true
    }

    /// A mode button: hold buttons show the mode while held, others toggle it.
    pub(super) fn mode_button(&mut self, mode: &str, hold: bool, press: bool, now: Instant) {
        // The attributes page lives inside the programming keypad: it toggles
        // with the keypad, and does nothing elsewhere.
        if mode == "attrs" {
            let next = match (self.pad_mode.as_str(), hold, press) {
                ("keypad", _, true) => "attrs",
                ("attrs", false, true) | ("attrs", true, false) => "keypad",
                _ => return,
            };
            self.set_mode(next.into(), now);
            return;
        }
        let next = match (hold, press) {
            (true, true) => mode.to_string(),
            (true, false) if self.pad_mode == mode => String::new(),
            (true, false) => return,
            (false, true) if self.pad_mode == mode => String::new(),
            (false, true) => mode.to_string(),
            (false, false) => return,
        };
        self.set_mode(next, now);
    }

    pub(super) fn set_mode(&mut self, mode: String, now: Instant) {
        self.screen_dirty(now);
        // A programming surface goes back to the keypad, not to faders.
        let mode = if self.prog_only && mode.is_empty() && self.locked.is_none() {
            "keypad".to_string()
        } else {
            mode
        };
        if mode == self.pad_mode {
            return;
        }
        self.pad_mode = mode;
        lock(&self.status).pad_mode = self.pad_mode.clone();
        self.midi_out
            .extend(self.device.encode_mode(&self.pad_mode));
        match self.pad_mode.as_str() {
            "" => {
                // Back to the virtual faders and their buttons.
                self.static_colours();
                return;
            }
            "keypad" | "attrs" => {}
            "pages" => {
                if self
                    .last_scan
                    .is_none_or(|t| now.saturating_duration_since(t) > RESCAN_AFTER)
                {
                    self.start_scan(now);
                }
            }
            kind => {
                let kind = kind.to_string();
                self.osc(cmd::palette_count(&kind));
            }
        }
        self.draw_mode();
    }

    /// Paint the grid for the current mode, and the mode buttons.
    pub(super) fn draw_mode(&mut self) {
        let mut pads = Vec::with_capacity(64);
        let grid = self.device.grid().unwrap_or((8, 8));
        let mut labels = std::collections::HashMap::new();
        // Attributes page: which wheels are on the knobs right now.
        let names: Vec<(u32, String)> =
            self.wheels.iter().map(|(i, w)| (*i, w.0.clone())).collect();
        let first = self.attr_pos();
        for slot in 0..(grid.0 as u32 * grid.1 as u32).min(PAGES) {
            let control = slot_pad(slot, grid);
            let colour = match self.pad_mode.as_str() {
                "" => continue,
                "keypad" => self
                    .mapping
                    .keypad_binding(&control, grid.1)
                    .and_then(|b| b.color)
                    .unwrap_or(0),
                "attrs" => match attr_pad(slot, grid) {
                    AttrPad::Wheel(pos) => match names.get(pos) {
                        Some((_, name)) => {
                            labels.insert(control.clone(), name.clone());
                            if (first..first + ATTR_KNOBS).contains(&pos) {
                                3 // white: on the knobs
                            } else {
                                attr_colour(name)
                            }
                        }
                        None => 0,
                    },
                    AttrPad::Softkey(n) => match self.softkeys.get(&n) {
                        Some(label) => {
                            labels.insert(control.clone(), label.clone());
                            2 // grey, like the softkey row on Eos
                        }
                        None => 0,
                    },
                    AttrPad::MoreSk => {
                        labels.insert(control.clone(), "More SK".into());
                        96 // amber
                    }
                    AttrPad::Blank => 0,
                },
                "pages" => {
                    let page = slot + 1;
                    if page as i32 == self.page {
                        3 // white: the page you're on
                    } else if self.page_content.get(&page) == Some(&true) {
                        96 // amber: has something on it
                    } else {
                        0
                    }
                }
                kind => match self.palettes.get(kind).and_then(|l| l.get(&slot)) {
                    Some((_, label)) if kind == "cp" => colour_for_label(label),
                    Some(_) => kind_colour(kind),
                    None => 0,
                },
            };
            pads.push((control, colour));
        }
        if self.pad_mode == "attrs" {
            // The knobs and buttons that change job on this page, for the
            // on-screen surface. Knobs: "name|value".
            for n in 0..ATTR_KNOBS {
                if let Some((name, shown, value, _)) = self.wheels.values().nth(first + n) {
                    let v = if shown.is_empty() {
                        value.map(|v| format!("{v:.0}")).unwrap_or_default()
                    } else {
                        shown.clone()
                    };
                    labels.insert(format!("knob.{}", n + 1), format!("{name}|{v}"));
                }
            }
            for (c, l) in [
                ("button.pattern_up", "Previous attribute group"),
                ("button.pattern_down", "Next attribute group"),
                ("button.grid_left", "More SK"),
                ("button.grid_right", "More SK"),
            ] {
                labels.insert(c.into(), l.into());
            }
        }
        lock(&self.status).pad_labels = labels;
        for (c, v) in pads {
            self.feedback(&c, v);
        }
        self.draw_mode_buttons();
    }

    /// Move the knobs to the start of the next (`dir` 1) or previous (-1)
    /// attribute group: intensity, focus, colour, image, beam, shutter.
    fn attr_group(&mut self, dir: i32) {
        let names: Vec<(u32, u8)> = self
            .wheels
            .iter()
            .map(|(i, w)| (*i, attr_colour(&w.0)))
            .collect();
        if names.is_empty() {
            return;
        }
        // Where each group starts.
        let starts: Vec<usize> = (0..names.len())
            .filter(|&p| p == 0 || names[p].1 != names[p - 1].1)
            .collect();
        let pos = self.attr_pos();
        let target = if dir > 0 {
            starts.iter().copied().find(|&s| s > pos)
        } else {
            starts.iter().copied().rev().find(|&s| s < pos)
        };
        if let Some(t) = target {
            self.attr_first = Some(names[t].0);
            let name = self.wheels[&names[t].0].0.clone();
            self.log(LogKind::Event, format!("Knobs: {name} and on"));
            self.draw_mode();
        }
    }

    /// Position (in Eos's wheel order) of the attribute on knob 1.
    pub(super) fn attr_pos(&self) -> usize {
        self.attr_first
            .and_then(|i| self.wheels.keys().position(|k| *k == i))
            .unwrap_or(0)
    }

    /// On the attributes page, knobs 1-4 turn the chosen Eos wheels, Pattern
    /// up / down step the knobs through the attribute groups (colour, gobo...)
    /// and Grid left / right page the softkeys (More SK).
    /// Returns true if it took the event.
    pub(super) fn attr_knob(&mut self, ev: &ControlEvent) -> bool {
        if self.pad_mode != "attrs" {
            return false;
        }
        let buttons = [
            "button.pattern_up",
            "button.pattern_down",
            "button.grid_left",
            "button.grid_right",
        ];
        if buttons.contains(&ev.control.as_str()) {
            if ev.kind == EventKind::Press {
                match ev.control.as_str() {
                    "button.pattern_up" => self.attr_group(-1),
                    "button.pattern_down" => self.attr_group(1),
                    _ => {
                        self.osc(cmd::key("more_softkeys"));
                        self.log(LogKind::Event, "More SK");
                    }
                }
            }
            return true;
        }
        let Some(n) = ev
            .control
            .strip_prefix("knob.")
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|n| (1..=ATTR_KNOBS).contains(n))
        else {
            return false;
        };
        let EventKind::Turn(d) = ev.kind else {
            return false;
        };
        let pos = self.attr_pos() + n - 1;
        if let Some(&index) = self.wheels.keys().nth(pos) {
            self.osc(cmd::active_wheel(index, d.clamp(-12, 12), false));
        }
        true
    }

    /// A keypad shown by a button chord (Launchpad): the chord buttons light
    /// in the keypad colour, and the other mode buttons go dark and do
    /// nothing unless `[keypad] keep_modes` is on.
    fn chord_keypad_showing(&self) -> bool {
        self.pad_mode == "keypad" && !self.mapping.file.keypad.chord.is_empty()
    }

    /// A mode button that's switched off while the keypad shows.
    pub(super) fn mode_button_hidden(&self, control: &str) -> bool {
        let k = &self.mapping.file.keypad;
        self.chord_keypad_showing() && !k.keep_modes && !k.chord.iter().any(|c| c == control)
    }

    /// Mode buttons show `color` normally and `color_active` while their mode is on.
    pub(super) fn draw_mode_buttons(&mut self) {
        let keypad = self.chord_keypad_showing();
        let keypad_col = self.mapping.file.keypad.color_value();
        let buttons: Vec<(String, u8)> = self
            .mapping
            .bindings
            .iter()
            .filter_map(|b| match &b.action {
                Action::Mode { .. }
                    if keypad && self.mapping.file.keypad.chord.contains(&b.control) =>
                {
                    Some((b.control.clone(), keypad_col))
                }
                Action::Mode { .. } if self.mode_button_hidden(&b.control) => {
                    Some((b.control.clone(), 0))
                }
                Action::Mode { mode, .. } => {
                    let on = *mode == self.pad_mode;
                    let v = if on {
                        b.color_active.unwrap_or(3)
                    } else {
                        b.color.unwrap_or(0)
                    };
                    Some((b.control.clone(), v))
                }
                _ => None,
            })
            .collect();
        for (c, v) in buttons {
            self.feedback(&c, v);
        }
    }

    /// Step a spare fader bank through every page to see which have content.
    fn start_scan(&mut self, now: Instant) {
        self.last_scan = Some(now);
        self.scan = Some(PageScan {
            page: 1,
            due: now + SCAN_STEP,
            found: false,
        });
        let count = self.mapping.file.fader_bank.count;
        self.osc(cmd::fader_bank_page(SCAN_BANK, 1, count));
    }

    pub(super) fn scan_tick(&mut self, now: Instant) {
        let Some(scan) = self.scan.clone() else {
            return;
        };
        if now < scan.due {
            return;
        }
        self.page_content.insert(scan.page, scan.found);
        if self.pad_mode == "pages" {
            self.draw_mode();
        }
        if scan.page >= PAGES {
            self.scan = None;
            return;
        }
        let page = scan.page + 1;
        self.scan = Some(PageScan {
            page,
            due: now + SCAN_STEP,
            found: false,
        });
        let count = self.mapping.file.fader_bank.count;
        self.osc(cmd::fader_bank_page(SCAN_BANK, page, count));
    }

    /// Eos messages the modes care about. Returns true if handled.
    pub(super) fn mode_eos(&mut self, ev: &EosEvent) -> bool {
        match ev {
            EosEvent::FaderName { bank, index, name } => {
                if *bank == SCAN_BANK {
                    if let Some(scan) = &mut self.scan {
                        scan.found |= !name.is_empty();
                    }
                } else if *bank == self.bank() {
                    if !name.is_empty() && self.page > 0 {
                        self.page_content.insert(self.page as u32, true);
                    }
                    // The Live view's scribble strips.
                    if let Some(f) = lock(&self.status)
                        .faders
                        .get_mut(index.saturating_sub(1) as usize)
                    {
                        f.name = name.clone();
                    }
                }
                true
            }
            EosEvent::PaletteCount { kind, count } => {
                let list = self.palettes.entry(kind.clone()).or_default();
                list.retain(|slot, _| *slot < *count);
                for i in 0..(*count).min(64) {
                    self.osc(cmd::palette_at(kind, i));
                }
                if self.pad_mode == *kind {
                    self.draw_mode();
                }
                true
            }
            EosEvent::Palette {
                kind,
                index,
                number,
                label,
            } => {
                if *index < 64 {
                    self.palettes
                        .entry(kind.clone())
                        .or_default()
                        .insert(*index, (number.clone(), label.clone()));
                    if self.pad_mode == *kind {
                        self.draw_mode();
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// When the run loop should next wake for timed work.
    pub fn next_due(&self) -> Option<Instant> {
        [
            self.page_sync_due,
            self.scan.as_ref().map(|s| s.due),
            self.lock_snap_due,
            self.lock_frame_due,
            self.screen_due,
            self.go_flash_due,
            self.lights_due,
            self.names_log_due,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_read_top_left_first() {
        assert_eq!(pad_slot("pad.8.1"), Some(0));
        assert_eq!(pad_slot("pad.8.8"), Some(7));
        assert_eq!(pad_slot("pad.1.8"), Some(63));
        assert_eq!(pad_slot("button.top.1"), None);
        assert_eq!(pad_slot_in("pad.4.16", (4, 16)), Some(15));
        assert_eq!(pad_slot_in("pad.1.1", (4, 16)), Some(48));
        assert_eq!(slot_pad(48, (4, 16)), "pad.1.1");
    }

    #[test]
    fn attribute_page_layout() {
        let g = (4, 16);
        assert_eq!(attr_pad(0, g), AttrPad::Wheel(0));
        assert_eq!(attr_pad(47, g), AttrPad::Wheel(47));
        assert_eq!(attr_pad(48, g), AttrPad::Softkey(1));
        assert_eq!(attr_pad(59, g), AttrPad::Softkey(12));
        assert_eq!(attr_pad(60, g), AttrPad::Blank);
        assert_eq!(attr_pad(63, g), AttrPad::MoreSk);
        assert_eq!(attr_colour("Effect"), 17, "not a colour because of 'ct'");
        assert_eq!(attr_colour("Color Whl"), 53);
        assert_eq!(attr_colour("Gobo Ind/Spd"), 17);
        assert_eq!(attr_colour("Zoom"), 90);
    }

    #[test]
    fn palette_colours_from_labels() {
        assert_eq!(colour_for_label("Deep Red"), 5);
        assert_eq!(colour_for_label("Congo"), 48);
        assert_eq!(colour_for_label("L201 CTB"), 3);
    }
}
