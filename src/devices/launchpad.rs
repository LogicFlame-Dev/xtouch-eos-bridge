//! Novation Launchpads.
//!
//! X, Mini MK3 and Pro MK3 run in Programmer Mode:
//! - 8x8 grid: notes `row*10 + col`, row 1 = bottom, col 1 = left -> `pad.<row>.<col>`.
//! - Top row buttons: CC 91-98 -> `button.top.1..8`.
//! - Right-hand column: CC 89, 79 ... 19 (top to bottom) -> `button.side.1..8`.
//!
//! MK2 runs in Session layout: same grid notes, but the top row is CC 104-111
//! and the right-hand column is notes 89, 79 ... 19.
//!
//! Pad colours are palette indices sent as note velocity / CC value on channel 1.
//!
//! Untested on hardware yet: SysEx and port names are from Novation's
//! programmer's reference and may need adjusting per OS.

use super::{CtlKind, DeviceInfo, MidiAddr, TableDevice};

#[derive(Debug, Clone, Copy)]
pub enum Model {
    Mk2,
    X,
    MiniMk3,
    ProMk3,
}

impl Model {
    fn sysex_id(self) -> u8 {
        match self {
            Model::Mk2 => 0x18,
            Model::X => 0x0C,
            Model::MiniMk3 => 0x0D,
            Model::ProMk3 => 0x0E,
        }
    }
}

const DEFAULT_MAPPING: &str = include_str!("../../mappings/launchpad.eosmap");

pub fn info(model: Model) -> DeviceInfo {
    match model {
        Model::Mk2 => DeviceInfo {
            id: "launchpad-mk2",
            name: "Novation Launchpad MK2",
            port_hints: &["launchpad mk2"],
            port_avoid: &[],
            default_mapping: DEFAULT_MAPPING,
            build: || Box::new(build(Model::Mk2)),
            grid: Some((8, 8)),
        },
        Model::X => DeviceInfo {
            id: "launchpad-x",
            name: "Novation Launchpad X",
            port_hints: &["launchpad x", "lpx"],
            port_avoid: &["daw"],
            default_mapping: DEFAULT_MAPPING,
            build: || Box::new(build(Model::X)),
            grid: Some((8, 8)),
        },
        Model::MiniMk3 => DeviceInfo {
            id: "launchpad-mini-mk3",
            name: "Novation Launchpad Mini MK3",
            port_hints: &["launchpad mini", "lpminimk3"],
            port_avoid: &["daw"],
            default_mapping: DEFAULT_MAPPING,
            build: || Box::new(build(Model::MiniMk3)),
            grid: Some((8, 8)),
        },
        Model::ProMk3 => DeviceInfo {
            id: "launchpad-pro-mk3",
            name: "Novation Launchpad Pro MK3",
            port_hints: &["launchpad pro", "lppromk3"],
            port_avoid: &["daw", "din"],
            default_mapping: DEFAULT_MAPPING,
            build: || Box::new(build(Model::ProMk3)),
            grid: Some((8, 8)),
        },
    }
}

fn mode_sysex(model: Model, programmer: bool) -> Option<Vec<u8>> {
    match model {
        // MK2: select Session layout on start; nothing to undo on exit.
        Model::Mk2 => {
            programmer.then(|| vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x18, 0x22, 0x00, 0xF7])
        }
        _ => Some(vec![
            0xF0,
            0x00,
            0x20,
            0x29,
            0x02,
            model.sysex_id(),
            0x0E,
            programmer as u8,
            0xF7,
        ]),
    }
}

pub fn build(model: Model) -> TableDevice {
    let mut d = TableDevice::new(0);
    for row in 1..=8u8 {
        for col in 1..=8u8 {
            d.add(
                format!("pad.{row}.{col}"),
                MidiAddr::Note(row * 10 + col),
                CtlKind::Button,
            );
        }
    }
    for n in 1..=8u8 {
        let side = 99 - n * 10;
        match model {
            Model::Mk2 => {
                d.add(
                    format!("button.top.{n}"),
                    MidiAddr::Cc(103 + n),
                    CtlKind::Button,
                );
                d.add(
                    format!("button.side.{n}"),
                    MidiAddr::Note(side),
                    CtlKind::Button,
                );
            }
            _ => {
                d.add(
                    format!("button.top.{n}"),
                    MidiAddr::Cc(90 + n),
                    CtlKind::Button,
                );
                d.add(
                    format!("button.side.{n}"),
                    MidiAddr::Cc(side),
                    CtlKind::Button,
                );
            }
        }
    }
    d.grid = Some((8, 8));
    d.rgb = Some(match model {
        Model::Mk2 => super::RgbSysex::Mk2,
        other => super::RgbSysex::Mk3(other.sysex_id()),
    });
    if let Some(m) = mode_sysex(model, true) {
        d.on_init(m);
    }

    // Clear every LED, then hand the Launchpad back to Live mode.
    let names: Vec<MidiAddr> = d.controls().map(|(_, c)| c.addr).collect();
    for addr in names {
        d.on_shutdown(match addr {
            MidiAddr::Note(n) => vec![0x90, n, 0],
            MidiAddr::Cc(n) => vec![0xB0, n, 0],
        });
    }
    if let Some(m) = mode_sysex(model, false) {
        d.on_shutdown(m);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{Device, EventKind};

    #[test]
    fn grid_and_buttons() {
        let mut d = build(Model::X);
        assert_eq!(d.decode(&[0x90, 11, 100]).unwrap().control, "pad.1.1");
        assert_eq!(d.decode(&[0x90, 88, 0]).unwrap().kind, EventKind::Release);
        assert_eq!(d.decode(&[0xB0, 89, 127]).unwrap().control, "button.side.1");
        assert_eq!(d.decode(&[0xB0, 19, 127]).unwrap().control, "button.side.8");
        assert_eq!(d.decode(&[0xB0, 91, 127]).unwrap().control, "button.top.1");
        assert_eq!(
            d.init_messages()[0],
            vec![0xF0, 0, 0x20, 0x29, 2, 0x0C, 0x0E, 1, 0xF7]
        );
    }

    #[test]
    fn rgb_sysex() {
        let d = build(Model::Mk2);
        let m = d.encode_rgb(&[("pad.1.1".into(), [255, 128, 0])]);
        assert_eq!(
            m,
            vec![vec![
                0xF0, 0, 0x20, 0x29, 2, 0x18, 0x0B, 11, 63, 32, 0, 0xF7
            ]]
        );
        let d = build(Model::MiniMk3);
        let m = d.encode_rgb(&[("pad.8.8".into(), [255, 0, 2])]);
        assert_eq!(
            m,
            vec![vec![
                0xF0, 0, 0x20, 0x29, 2, 0x0D, 3, 3, 88, 127, 0, 1, 0xF7
            ]]
        );
    }

    #[test]
    fn mk2_layout() {
        let mut d = build(Model::Mk2);
        assert_eq!(d.decode(&[0x90, 11, 127]).unwrap().control, "pad.1.1");
        assert_eq!(d.decode(&[0xB0, 104, 127]).unwrap().control, "button.top.1");
        assert_eq!(d.decode(&[0x90, 89, 127]).unwrap().control, "button.side.1");
        assert_eq!(d.decode(&[0x90, 19, 0]).unwrap().kind, EventKind::Release);
    }
}
