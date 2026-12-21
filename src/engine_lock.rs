//! Surface lock.
//!
//! Pressing the mapping's `[lock] sequence` in order locks the surface: every
//! fader, pad, button and encoder is ignored until the sequence is pressed
//! again. Motor faders keep following Eos, and one pushed by hand goes back.
//! Pad surfaces show an animated gradient padlock; the X-Touch blinks its
//! fader buttons.

use std::time::{Duration, Instant};

use super::{lock, Core, LogKind, LOCK_SNAP_AFTER};
use crate::devices::{ControlEvent, EventKind};
use crate::eos::cmd;

/// Padlock for a short grid (the Fire's 4 rows), top row first: the shackle,
/// then a closed body with the keyhole in the middle.
const ICON_SHORT: [&str; 4] = [
    "..####..", //
    "########", //
    "###..###", //
    "########", //
];

/// Padlock on the 8x8 grid, top row first. `#` lit, `.` dark.
const ICON: [&str; 8] = [
    "..####..", //
    ".#....#.", //
    ".#....#.", //
    "########", //
    "###..###", //
    "###..###", //
    "########", //
    ".######.", //
];

const PAD_FRAME: Duration = Duration::from_millis(80);
const BLINK_FRAME: Duration = Duration::from_millis(500);

/// The colour at `u` (0..1, wrapping) along a looping gradient.
pub fn gradient(stops: &[[u8; 3]], u: f32) -> [u8; 3] {
    match stops.len() {
        0 => [255, 255, 255],
        1 => stops[0],
        n => {
            let x = u.rem_euclid(1.0) * n as f32;
            let i = (x.floor() as usize).min(n - 1);
            let f = x - i as f32;
            let (a, b) = (stops[i], stops[(i + 1) % n]);
            let mix = |k: usize| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * f).round() as u8;
            [mix(0), mix(1), mix(2)]
        }
    }
}

#[cfg(test)]
/// The lock icon's colours at time `t` seconds on the 8x8 grid.
pub fn icon_frame(stops: &[[u8; 3]], speed: f32, t: f32) -> Vec<(String, [u8; 3])> {
    icon_frame_in((8, 8), stops, speed, t)
}

/// The lock icon centred on a `rows` x `cols` grid: (control, RGB), black for dark pads.
pub fn icon_frame_in(
    (rows, cols): (u8, u8),
    stops: &[[u8; 3]],
    speed: f32,
    t: f32,
) -> Vec<(String, [u8; 3])> {
    let icon: &[&str] = if rows >= 8 { &ICON } else { &ICON_SHORT };
    let (rows, cols) = (rows as usize, cols as usize);
    let left = cols.saturating_sub(8) / 2;
    let span = (rows + cols).max(2) as f32 - 2.0;
    let mut out = Vec::with_capacity(rows * cols);
    for i in 0..rows {
        for j in 0..cols {
            let lit = icon
                .get(i)
                .and_then(|line| line.as_bytes().get(j.wrapping_sub(left)))
                .is_some_and(|ch| *ch == b'#');
            let c = if lit {
                // Diagonal sweep, moving with time.
                gradient(stops, (i + j) as f32 / span * 0.5 - t * speed)
            } else {
                [0, 0, 0]
            };
            out.push((format!("pad.{}.{}", rows - i, j + 1), c));
        }
    }
    out
}

impl Core {
    fn has_pads(&self) -> bool {
        self.device.grid().is_some()
    }

    /// Returns true if the event was used by the lock (sequence or locked).
    pub(super) fn lock_input(&mut self, ev: &ControlEvent, now: Instant) -> bool {
        let cfg = &self.mapping.file.lock;
        if ev.kind == EventKind::Press && !cfg.sequence.is_empty() {
            let window = Duration::from_millis(cfg.window_ms.max(200));
            let (pos, last) = self.lock_seq;
            let pos = if last.is_some_and(|t| now.saturating_duration_since(t) <= window) {
                pos
            } else {
                0
            };
            let pos = if cfg.sequence.get(pos) == Some(&ev.control) {
                pos + 1
            } else if cfg.sequence[0] == ev.control {
                1
            } else {
                0
            };
            if pos == cfg.sequence.len() {
                self.lock_seq = (0, None);
                let on = self.locked.is_none();
                self.set_locked(on, now);
                return true;
            }
            self.lock_seq = (pos, Some(now));
        }
        if self.locked.is_none() {
            return false;
        }
        // A motor fader pushed by hand goes back once it's let go.
        if let EventKind::Absolute(v) = ev.kind {
            if self.device.is_motor(&ev.control) {
                let phys = self.mapping.file.from_surface(&ev.control, v);
                if !self.is_motor_echo(&ev.control, phys, now) {
                    self.lock_snap_due = Some(now + LOCK_SNAP_AFTER);
                }
            }
        }
        true
    }

    /// Lock or unlock from the surface or the app; also the console if set to.
    pub fn set_locked(&mut self, on: bool, now: Instant) {
        if self.mapping.file.lock.lock_eos && self.eos_locked != Some(on) {
            // console_lockout toggles, so only send it when the console differs.
            self.osc(cmd::key("console_lockout"));
            self.eos_locked = Some(on);
        }
        self.apply_lock(on, now);
    }

    /// Follow another surface's lock (two surfaces lock together). Never
    /// touches the console: the surface that locked has done that.
    pub fn mirror_lock(&mut self, on: bool, now: Instant) {
        self.apply_lock(on, now);
    }

    /// Whether the surface is locked.
    pub fn is_locked(&self) -> bool {
        self.locked.is_some()
    }

    /// The console locked or unlocked itself (Shift+Escape, a macro...).
    pub(super) fn eos_lock_event(&mut self, on: bool, now: Instant) {
        self.eos_locked = Some(on);
        let word = if on { "locked" } else { "unlocked" };
        self.log(LogKind::Info, format!("Console {word}"));
        if self.mapping.file.lock.follow_eos {
            self.apply_lock(on, now);
        }
    }

    fn apply_lock(&mut self, on: bool, now: Instant) {
        self.screen_dirty(now);
        if on == self.locked.is_some() {
            return;
        }
        if on {
            // Let go of anything held, so nothing is left stuck on.
            let held: Vec<u32> = self.bumps.keys().copied().collect();
            for n in held {
                self.bump_off(n, now);
            }
            self.pad_mode.clear();
            self.locked = Some(now);
            {
                let mut st = lock(&self.status);
                st.locked = true;
                st.pad_mode.clear();
            }
            self.log(LogKind::Event, "Surface locked");
            if self.has_pads() {
                // Everything dark except the padlock.
                let buttons: Vec<String> = self
                    .mapping
                    .bindings
                    .iter()
                    .map(|b| b.control.clone())
                    .filter(|c| !c.starts_with("pad."))
                    .collect();
                for c in buttons {
                    self.feedback_raw(&c, 0);
                }
            }
            self.lock_frame_due = Some(now);
            self.lock_tick(now);
        } else {
            self.locked = None;
            self.lock_frame_due = None;
            self.lock_snap_due = None;
            {
                let mut st = lock(&self.status);
                st.locked = false;
                st.surface_rgb.clear();
            }
            self.log(LogKind::Event, "Surface unlocked");
            self.static_colours();
            self.page_ring();
            self.refresh_rings();
            self.resync_motors(now);
            if self.prog_only {
                self.set_mode("keypad".into(), now);
            }
        }
    }

    pub(super) fn lock_tick(&mut self, now: Instant) {
        if self.lock_snap_due.is_some_and(|t| now >= t) {
            self.lock_snap_due = None;
            // Put hand-moved motors back where Eos has them.
            self.last_hand.clear();
            self.resync_motors(now);
        }
        let (Some(since), Some(due)) = (self.locked, self.lock_frame_due) else {
            return;
        };
        if now < due {
            return;
        }
        let t = now.saturating_duration_since(since).as_secs_f32();
        if self.has_pads() {
            let cfg = &self.mapping.file.lock;
            let grid = self.device.grid().unwrap_or((8, 8));
            let frame = icon_frame_in(grid, &cfg.rgb_stops(), cfg.speed, t);
            let msgs = self.device.encode_rgb(&frame);
            if msgs.is_empty() {
                // No RGB on this surface: a plain white padlock.
                for (c, rgb) in &frame {
                    let v = if *rgb == [0, 0, 0] { 0 } else { 3 };
                    self.feedback_raw(c, v);
                }
            } else {
                self.midi_out.extend(msgs);
            }
            lock(&self.status).surface_rgb = frame.into_iter().collect();
            self.lock_frame_due = Some(now + PAD_FRAME);
        } else {
            // Fader buttons blink.
            let on = ((t / BLINK_FRAME.as_secs_f32()) as u64) & 1 == 0;
            for n in 1..=9 {
                let c = format!("button.fader.{n}");
                if self.device.knows(&c) {
                    self.feedback_raw(&c, if on { 127 } else { 0 });
                }
            }
            self.lock_frame_due = Some(now + BLINK_FRAME);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_loops_through_stops() {
        let s = [[255, 0, 0], [0, 0, 255]];
        assert_eq!(gradient(&s, 0.0), [255, 0, 0]);
        assert_eq!(gradient(&s, 0.5), [0, 0, 255]);
        assert_eq!(gradient(&s, 0.25), [128, 0, 128]);
        assert_eq!(gradient(&s, 1.0), [255, 0, 0]);
        assert_eq!(gradient(&[[1, 2, 3]], 0.7), [1, 2, 3]);
    }

    #[test]
    fn icon_has_a_keyhole() {
        let f = icon_frame(&[[255, 255, 255]], 0.0, 0.0);
        let get = |c: &str| f.iter().find(|(n, _)| n == c).unwrap().1;
        assert_eq!(get("pad.4.4"), [0, 0, 0]);
        assert_eq!(get("pad.4.1"), [255, 255, 255]);
        assert_eq!(get("pad.8.1"), [0, 0, 0]);
        assert_eq!(f.len(), 64);
        // The Fire's 4 rows: a closed padlock, centred, standing still.
        let f = icon_frame_in((4, 16), &[[255, 255, 255]], 0.0, 0.0);
        let get = |c: &str| f.iter().find(|(n, _)| n == c).unwrap().1;
        assert_eq!(f.len(), 64);
        assert_eq!(get("pad.4.7"), [255, 255, 255]); // shackle top, centred
        assert_eq!(get("pad.2.8"), [0, 0, 0]); // keyhole
        assert_eq!(get("pad.1.8"), [255, 255, 255]); // closed bottom
        assert_eq!(get("pad.1.1"), [0, 0, 0]);
        let lit = |f: &[(String, [u8; 3])]| {
            f.iter()
                .filter(|(_, c)| *c != [0, 0, 0])
                .map(|(n, _)| n.clone())
                .collect::<Vec<_>>()
        };
        let later = icon_frame_in((4, 16), &[[255, 255, 255]], 0.0, 1.0);
        assert_eq!(lit(&f), lit(&later), "it doesn't move");
    }
}
