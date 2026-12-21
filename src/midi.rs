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

pub fn open_input(
    name: &str,
    tx: mpsc::UnboundedSender<Vec<u8>>,
) -> Result<MidiInputConnection<()>> {
    let mut midi = MidiInput::new(CLIENT)?;
    midi.ignore(midir::Ignore::ActiveSense | midir::Ignore::Time);
    let port = midi
        .ports()
        .into_iter()
        .find(|p| midi.port_name(p).ok().as_deref() == Some(name))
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
    let port = midi
        .ports()
        .into_iter()
        .find(|p| midi.port_name(p).ok().as_deref() == Some(name))
        .ok_or_else(|| anyhow!("MIDI output {name:?} not found"))?;
    midi.connect(&port, "eos-bridge-out")
        .map_err(|e| anyhow!("{e}"))
        .with_context(|| format!("could not open MIDI output {name:?}"))
}
