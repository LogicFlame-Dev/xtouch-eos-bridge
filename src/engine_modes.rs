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
        if self.pad_mode == "pages" {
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
            "keypad" => {}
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
        for slot in 0..(grid.0 as u32 * grid.1 as u32).min(PAGES) {
            let control = slot_pad(slot, grid);
            let colour = match self.pad_mode.as_str() {
                "" => continue,
                "keypad" => self
                    .mapping
                    .keypad_binding(&control, grid.1)
                    .and_then(|b| b.color)
                    .unwrap_or(0),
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
        for (c, v) in pads {
            self.feedback(&c, v);
        }
        self.draw_mode_buttons();
    }

    /// Mode buttons show `color` normally and `color_active` while their mode is on.
    pub(super) fn draw_mode_buttons(&mut self) {
        let buttons: Vec<(String, u8)> = self
            .mapping
            .bindings
            .iter()
            .filter_map(|b| match &b.action {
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
            EosEvent::FaderName { bank, name, .. } => {
                if *bank == SCAN_BANK {
                    if let Some(scan) = &mut self.scan {
                        scan.found |= !name.is_empty();
                    }
                } else if *bank == self.bank() && !name.is_empty() && self.page > 0 {
                    self.page_content.insert(self.page as u32, true);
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
    fn palette_colours_from_labels() {
        assert_eq!(colour_for_label("Deep Red"), 5);
        assert_eq!(colour_for_label("Congo"), 48);
        assert_eq!(colour_for_label("L201 CTB"), 3);
    }
}
