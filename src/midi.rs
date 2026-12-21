//! MIDI port discovery and connections (midir: WinMM on Windows, CoreMIDI on macOS, ALSA on Linux).

use anyhow::{anyhow, Context, Result};
use midir::{MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use tokio::sync::mpsc;

use crate::devices::DeviceInfo;

const CLIENT: &str = "eos-bridge";

pub fn input_names() -> Vec<String> {
    MidiInput::new(CLIENT)
        .map(|m| {
            m.ports()
                .iter()
                .filter_map(|p| m.port_name(p).ok())
                .collect()
        })
        .unwrap_or_default()
}

pub fn output_names() -> Vec<String> {
    MidiOutput::new(CLIENT)
        .map(|m| {
            m.ports()
                .iter()
                .filter_map(|p| m.port_name(p).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Best port for a device: matches a hint, preferring ones that avoid `port_avoid`.
pub fn best_port(names: &[String], info: &DeviceInfo) -> Option<String> {
    let lower = |s: &str| s.to_ascii_lowercase();
    let matches: Vec<&String> = names
        .iter()
        .filter(|n| info.port_hints.iter().any(|h| lower(n).contains(h)))
        .collect();
    matches
        .iter()
        .find(|n| !info.port_avoid.iter().any(|a| lower(n).contains(a)))
        .or(matches.first())
        .map(|s| s.to_string())
}

/// Which device a set of port names most likely belongs to.
pub fn detect(names: &[String], devices: &[DeviceInfo]) -> Option<usize> {
    devices.iter().position(|d| best_port(names, d).is_some())
}

/// A port name without the parts that change when a device is plugged in
/// again: ALSA's client:port numbers ("Launchpad MK2 MIDI 1 40:0") and
/// Windows' "2- " prefix for a second copy.
pub fn port_key(name: &str) -> String {
    let mut s = name.trim();
    if let Some((rest, last)) = s.rsplit_once(' ') {
        let numbered = last
            .split_once(':')
            .is_some_and(|(a, b)| a.parse::<u32>().is_ok() && b.parse::<u32>().is_ok());
        if numbered {
            s = rest.trim_end();
        }
    }
    if let Some((n, rest)) = s.split_once("- ") {
        if n.parse::<u32>().is_ok() {
            s = rest;
        }
    }
    s.to_string()
}

/// The port called `name` now: the same name, or failing that the same
/// device under its new numbers after being plugged in again.
pub fn find_port<'a>(names: &'a [String], name: &str) -> Option<&'a String> {
    names
        .iter()
        .find(|n| *n == name)
        .or_else(|| names.iter().find(|n| port_key(n) == port_key(name)))
}

pub fn open_input(
    name: &str,
    tx: mpsc::UnboundedSender<Vec<u8>>,
) -> Result<MidiInputConnection<()>> {
    let mut midi = MidiInput::new(CLIENT)?;
    midi.ignore(midir::Ignore::ActiveSense | midir::Ignore::Time);
    let names: Vec<String> = midi
        .ports()
        .iter()
        .map(|p| midi.port_name(p).unwrap_or_default())
        .collect();
    let want = find_port(&names, name).cloned();
    let port = midi
        .ports()
        .into_iter()
        .find(|p| midi.port_name(p).ok() == want)
        .ok_or_else(|| anyhow!("MIDI input {name:?} not found"))?;
    midi.connect(
        &port,
        "eos-bridge-in",
        move |_t, msg, _| {
            let _ = tx.send(msg.to_vec());
        },
        (),
    )
    .map_err(|e| anyhow!("could not open MIDI input {name:?}: {e}"))
}

pub fn open_output(name: &str) -> Result<MidiOutputConnection> {
    let midi = MidiOutput::new(CLIENT)?;
    let names: Vec<String> = midi
        .ports()
        .iter()
        .map(|p| midi.port_name(p).unwrap_or_default())
        .collect();
    let want = find_port(&names, name).cloned();
    let port = midi
        .ports()
        .into_iter()
        .find(|p| midi.port_name(p).ok() == want)
        .ok_or_else(|| anyhow!("MIDI output {name:?} not found"))?;
    midi.connect(&port, "eos-bridge-out")
        .map_err(|e| anyhow!("{e}"))
        .with_context(|| format!("could not open MIDI output {name:?}"))
}

/// A surface's MIDI ports, reopened by themselves when the surface is
/// unplugged and plugged in again (or its USB connection drops).
pub struct Ports {
    pub midi_in: String,
    pub midi_out: String,
    tx: mpsc::UnboundedSender<Vec<u8>>,
    input: Option<MidiInputConnection<()>>,
    output: Option<MidiOutputConnection>,
    /// A send failed since the last check.
    send_failed: bool,
}

/// What [`Ports::check`] found.
#[derive(Debug, PartialEq)]
pub enum Link {
    Same,
    Lost,
    Back,
}

impl Ports {
    pub fn open(midi_in: &str, midi_out: &str, tx: mpsc::UnboundedSender<Vec<u8>>) -> Result<Self> {
        let input = open_input(midi_in, tx.clone())?;
        let output = open_output(midi_out)?;
        Ok(Self {
            midi_in: midi_in.to_string(),
            midi_out: midi_out.to_string(),
            tx,
            input: Some(input),
            output: Some(output),
            send_failed: false,
        })
    }

    pub fn connected(&self) -> bool {
        self.output.is_some()
    }

    /// Send to the surface. A failed send means it's gone: the ports close,
    /// and [`Ports::check`] opens them again once it's back.
    pub fn send(&mut self, bytes: &[u8]) -> bool {
        let Some(out) = self.output.as_mut() else {
            return false;
        };
        if out.send(bytes).is_err() {
            self.drop_ports();
            self.send_failed = true;
            return false;
        }
        true
    }

    fn drop_ports(&mut self) {
        // Closing a port whose device is gone can block on some systems; it's
        // done once, here, rather than on every send.
        self.output = None;
        self.input = None;
    }

    /// Notice the surface going away or coming back (call every second or so).
    pub fn check(&mut self) -> Link {
        if std::mem::take(&mut self.send_failed) {
            return Link::Lost;
        }
        let present = find_port(&input_names(), &self.midi_in).is_some()
            && find_port(&output_names(), &self.midi_out).is_some();
        match (self.connected(), present) {
            (true, false) => {
                self.drop_ports();
                Link::Lost
            }
            (false, true) => {
                let input = open_input(&self.midi_in, self.tx.clone());
                let output = open_output(&self.midi_out);
                match (input, output) {
                    (Ok(i), Ok(o)) => {
                        self.input = Some(i);
                        self.output = Some(o);
                        Link::Back
                    }
                    // Not ready yet (it's still starting up): try again next time.
                    _ => Link::Same,
                }
            }
            _ => Link::Same,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_found_again_after_replugging() {
        assert_eq!(
            port_key("Launchpad MK2:Launchpad MK2 MIDI 1 40:0"),
            "Launchpad MK2:Launchpad MK2 MIDI 1"
        );
        assert_eq!(port_key("2- X-TOUCH COMPACT"), "X-TOUCH COMPACT");
        assert_eq!(port_key("FL STUDIO FIRE"), "FL STUDIO FIRE");
        let now = vec![
            "Midi Through:Midi Through Port-0 14:0".to_string(),
            "Launchpad MK2:Launchpad MK2 MIDI 1 44:0".to_string(),
        ];
        assert_eq!(
            find_port(&now, "Launchpad MK2:Launchpad MK2 MIDI 1 40:0").map(String::as_str),
            Some("Launchpad MK2:Launchpad MK2 MIDI 1 44:0")
        );
        assert_eq!(
            find_port(&now, "FL STUDIO FIRE:FL STUDIO FIRE Jack 1 36:0"),
            None
        );
    }
}
