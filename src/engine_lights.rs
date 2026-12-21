//! Status lights (the Akai Fire's four lights beside the mute buttons).
//!
//! Each light shows one thing from the mapping's `lights` list. They are
//! worked out again after every event and a few times a second (Eos going
//! offline has no event), and only sent when they change.

use std::time::{Duration, Instant};

use super::{lock, Core};
use crate::devices::Light;
use crate::mapping::StatusLight;

/// How often the lights are checked when nothing else happens. Also the
/// flash rate of a pending cue, in step with the GO button.
pub(super) const LIGHTS_TICK: Duration = Duration::from_millis(450);

impl Core {
    /// Work the lights out again and send any that changed.
    pub(super) fn lights_update(&mut self, now: Instant) {
        let n = self.device.status_lights();
        if n == 0 {
            return;
        }
        if self.lights_due.is_none_or(|t| now >= t) {
            self.lights_flash = !self.lights_flash;
            self.lights_due = Some(now + LIGHTS_TICK);
        }
        let want: Vec<Light> = {
            let st = lock(&self.status);
            (0..n)
                .map(|i| {
                    let kind = self.mapping.file.lights.get(i).copied().unwrap_or_default();
                    match kind {
                        StatusLight::Off => Light::Off,
                        StatusLight::Eos => {
                            if st.eos_online() {
                                Light::Green
                            } else if st.eos_last_rx.is_none() {
                                // Never heard from Eos yet.
                                Light::DullRed
                            } else {
                                Light::Red
                            }
                        }
                        StatusLight::Cue => {
                            if st.cue_progress.is_some_and(|p| p > 0.0 && p < 1.0) {
                                Light::Red
                            } else if st.cue_pending.is_some() {
                                if self.lights_flash {
                                    Light::Green
                                } else {
                                    Light::DullGreen
                                }
                            } else {
                                Light::Off
                            }
                        }
                        StatusLight::Selection => {
                            if st.selected > 0 {
                                Light::Green
                            } else {
                                Light::Off
                            }
                        }
                        StatusLight::Lock => {
                            if st.locked {
                                Light::Red
                            } else {
                                Light::Off
                            }
                        }
                        StatusLight::Keypad => {
                            if self.pad_mode == "keypad" {
                                Light::Green
                            } else {
                                Light::Off
                            }
                        }
                    }
                })
                .collect()
        };
        for (i, l) in want.iter().enumerate() {
            if self.lights_sent.get(i) != Some(l) {
                self.midi_out.extend(self.device.encode_light(i, *l));
            }
        }
        if self.lights_sent != want {
            lock(&self.status).lights = want.clone();
            self.lights_sent = want;
        }
    }
}
