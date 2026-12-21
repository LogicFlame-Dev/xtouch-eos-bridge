//! Status screen on surfaces that have one (the Akai Fire's OLED).
//!
//! The engine redraws the screen a moment after anything it shows changes
//! (page, cue, selection, lock, pad mode, a knob being touched) and once a
//! second for the Eos online flag, but only sends it when the picture changed.

use std::time::{Duration, Instant};

use super::{lock, Core};
use crate::mapping::{self, Action};
use crate::screen::{self, View};

/// Wait this long after a change so a burst of updates draws once.
const SCREEN_SETTLE: Duration = Duration::from_millis(60);
/// Redraw at least this often (Eos going offline has no event).
const SCREEN_IDLE: Duration = Duration::from_secs(1);
/// Send the picture again this often even when it hasn't changed, so the
/// Fire never blanks its screen for lack of updates.
const SCREEN_KEEPALIVE: Duration = Duration::from_secs(2);
/// A long show name on the locked screen scrolls one step per frame.
const SCROLL_FRAME: Duration = Duration::from_millis(60);
/// Pixels per scroll step.
const SCROLL_STEP: u32 = 2;
/// Keep showing a knob's value this long after the hand lets go.
pub(super) const KNOB_LINGER: Duration = Duration::from_millis(1500);

impl Core {
    /// Something on the screen may have changed: redraw soon.
    pub(super) fn screen_dirty(&mut self, now: Instant) {
        if !self.device.has_screen() {
            return;
        }
        let soon = now + SCREEN_SETTLE;
        if self.screen_due.is_none_or(|t| t > soon) {
            self.screen_due = Some(soon);
        }
    }

    /// A knob's touch sensor: show its name and value while touched.
    pub(super) fn knob_touch(&mut self, knob: &str, down: bool, now: Instant) {
        if !self.device.has_screen() {
            return;
        }
        if down {
            self.knob_shown = Some((knob.to_string(), None));
        } else if let Some((k, until)) = &mut self.knob_shown {
            if k == knob {
                *until = Some(now + KNOB_LINGER);
            }
        }
        self.screen_dirty(now);
    }

    /// The touched knob's name and value, as Eos shows it.
    fn knob_view(&self) -> Option<(String, String)> {
        let (knob, _) = self.knob_shown.as_ref()?;
        // Attributes page: the knob turns the Eos wheel shown on its pad.
        if self.pad_mode == "attrs" {
            let n: usize = knob.strip_prefix("knob.")?.parse().ok()?;
            let (name, shown, value, _) = self.wheels.values().nth(self.attr_pos() + n - 1)?;
            let value = if shown.is_empty() {
                value
                    .map(|v| format!("{v:.0}"))
                    .unwrap_or_else(|| "-".into())
            } else {
                shown.clone()
            };
            return Some((name.clone(), value));
        }
        let b = self
            .mapping
            .bindings
            .iter()
            .find(|b| &b.control == knob && !matches!(b.action, Action::Mode { .. }))?;
        let (name, value) = match &b.action {
            Action::Param { path, .. } => {
                let st = lock(&self.status);
                let value = st
                    .param_text
                    .get(path)
                    .cloned()
                    .or_else(|| st.params.get(path).map(|v| format!("{v:.0}")))
                    .unwrap_or_else(|| "-".into());
                // Name the parameter, not the knob's printed label ("Volume").
                let name = match path.rsplit('/').next().unwrap_or(path) {
                    "intens" => "Intensity",
                    "ctc" => "CTC",
                    n => n,
                };
                return Some((name.to_string(), value));
            }
            Action::Fader(n) => {
                let l = self.levels.get(n).copied().unwrap_or(0.0);
                (format!("Fader {n}"), format!("{:.0}%", l * 100.0))
            }
            Action::BankUp | Action::BankDown => ("Page".into(), self.page.to_string()),
            _ => (knob.to_string(), String::new()),
        };
        Some((b.label.clone().unwrap_or(name), value))
    }

    /// What the screen should show right now.
    pub(super) fn screen_view(&self) -> View {
        let st = lock(&self.status);
        View {
            page: self.page,
            selected: self.selected,
            eos_online: st.eos_online(),
            locked: self.locked.is_some(),
            show: st.show_name.clone(),
            scroll: 0,
            cmd: (self.pad_mode == "keypad").then(|| st.cmd_line.clone()),
            cue: st.cue_active.clone(),
            next: st.cue_pending.clone(),
            progress: st.cue_progress,
            mode: if self.pad_mode.is_empty() {
                String::new()
            } else {
                mapping::mode_name(&self.pad_mode).to_string()
            },
            knob: None,
        }
    }

    /// Redraw the screen if it's due, and send it if the picture changed.
    pub(super) fn screen_tick(&mut self, now: Instant) {
        if !self.device.has_screen() || self.screen_due.is_some_and(|t| now < t) {
            return;
        }
        if self
            .knob_shown
            .as_ref()
            .is_some_and(|(_, until)| until.is_some_and(|u| now >= u))
        {
            self.knob_shown = None;
        }
        let mut view = self.screen_view();
        view.knob = self.knob_view();
        let scrolling = view.locked && screen::show_scrolls(&view.show);
        if let (true, Some(since)) = (scrolling, self.locked) {
            let frames =
                now.saturating_duration_since(since).as_millis() / SCROLL_FRAME.as_millis();
            view.scroll = frames as u32 * SCROLL_STEP;
        }
        let px = screen::render(&view);
        let stale = self
            .screen_sent
            .is_none_or(|t| now.saturating_duration_since(t) >= SCREEN_KEEPALIVE);
        if px != self.screen_last || stale {
            self.midi_out.extend(self.device.encode_screen(&px));
            self.screen_sent = Some(now);
            lock(&self.status).screen = px.clone();
            self.screen_last = px;
        }
        // Next: when a lingering knob value should go, or the idle refresh.
        let linger = self.knob_shown.as_ref().and_then(|(_, u)| *u);
        let idle = if scrolling { SCROLL_FRAME } else { SCREEN_IDLE };
        self.screen_due = Some(linger.map_or(now + idle, |u| u.min(now + idle)));
    }
}
