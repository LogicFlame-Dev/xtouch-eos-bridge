//! Behringer X-Touch Compact in standard (MIDI CC) mode.
//!
//! Layout taken from the Node.js bridge:
//! - Faders 1-9: CC 1-9 (motorised). "Fader 10": CC 23.
//! - Top-row encoders: CC 10-17. Right-hand encoders: CC 18-21.
//! - Page encoder ring: CC 22.
//! - Buttons under faders: notes 40-48. Everything else is reachable as `note.N` / `cc.N`.
//! - Fader touch: CC 101-109 (`fader.N.touch`), used to tell a hand from the motor.
//!
//! Layer B (the LAYER B button) sends its own numbers, per Behringer's MIDI map:
//! faders CC 28-36 (`fader.b.N`), touch CC 111-119, top encoders CC 37-44
//! (`encoder.b.top.N`), right encoders CC 45-48 (`encoder.b.right.N`), buttons under
//! the faders notes 95-103 (`button.b.fader.N`). Layer B faders are driven on CC
//! 28-36 and layer B encoders re-centred on CC 37-48, like layer A.

use super::{CtlKind, DeviceInfo, MidiAddr, TableDevice};

pub fn info() -> DeviceInfo {
    DeviceInfo {
        id: "xtouch-compact",
        name: "Behringer X-Touch Compact",
        port_hints: &["x-touch compact", "x-touch-compact", "xtouch compact"],
        port_avoid: &[],
        default_mapping: include_str!("../../mappings/xtouch-compact.eosmap"),
        build: || Box::new(build()),
        grid: None,
    }
}

pub fn build() -> TableDevice {
    let mut d = TableDevice::new(0);
    for n in 1..=9u8 {
        d.add(
            format!("fader.{n}"),
            MidiAddr::Cc(n),
            CtlKind::Fader { motor: true },
        );
        d.add(
            format!("button.fader.{n}"),
            MidiAddr::Note(39 + n),
            CtlKind::Button,
        );
    }
    for n in 1..=9u8 {
        d.add(
            format!("fader.{n}.touch"),
            MidiAddr::Cc(100 + n),
            CtlKind::Button,
        );
        // Layer B faders are motorised too and take their own CC back.
        d.add(
            format!("fader.b.{n}"),
            MidiAddr::Cc(27 + n),
            CtlKind::Fader { motor: true },
        );
        d.add_input_only(
            format!("fader.b.{n}.touch"),
            MidiAddr::Cc(110 + n),
            CtlKind::Button,
        );
        d.add_input_only(
            format!("button.b.fader.{n}"),
            MidiAddr::Note(94 + n),
            CtlKind::Button,
        );
    }
    for n in 1..=8u8 {
        d.add(
            format!("encoder.b.top.{n}"),
            MidiAddr::Cc(36 + n),
            CtlKind::Encoder,
        );
    }
    for n in 1..=4u8 {
        d.add(
            format!("encoder.b.right.{n}"),
            MidiAddr::Cc(44 + n),
            CtlKind::Encoder,
        );
    }
    d.add("fader.10", MidiAddr::Cc(23), CtlKind::Fader { motor: true });
    for n in 1..=8u8 {
        d.add(
            format!("encoder.top.{n}"),
            MidiAddr::Cc(9 + n),
            CtlKind::Encoder,
        );
    }
    for n in 1..=4u8 {
        d.add(
            format!("encoder.right.{n}"),
            MidiAddr::Cc(17 + n),
            CtlKind::Encoder,
        );
    }
    d.add("encoder.page", MidiAddr::Cc(22), CtlKind::Encoder);

    // GO button LED feedback, as the Node version sent on startup.
    d.on_init(vec![0xB0, 64, 127]);
    d.on_init(vec![0xB0, 65, 64]);
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{Device, EventKind, Feedback};

    #[test]
    fn decodes_layout() {
        let mut d = build();
        let e = d.decode(&[0xB0, 23, 127]).unwrap();
        assert_eq!(e.control, "fader.10");
        assert_eq!(e.kind, EventKind::Absolute(1.0));
        assert_eq!(
            d.decode(&[0x90, 40, 127]).unwrap().control,
            "button.fader.1"
        );
        assert_eq!(d.decode(&[0x80, 48, 0]).unwrap().kind, EventKind::Release);
        assert_eq!(d.decode(&[0x90, 54, 127]).unwrap().control, "note.54");
        assert_eq!(
            d.decode(&[0xB0, 18, 65]).unwrap().kind,
            EventKind::Encoder(65)
        );
        assert!(d.is_motor("fader.3"));
        assert_eq!(
            d.decode(&[0xB0, 109, 127]).unwrap().control,
            "fader.9.touch"
        );
        assert_eq!(d.decode(&[0xB0, 28, 64]).unwrap().control, "fader.b.1");
        assert_eq!(
            d.decode(&[0xB0, 37, 65]).unwrap().kind,
            EventKind::Encoder(65)
        );
        assert!(d.is_motor("fader.b.1"));
        assert_eq!(
            d.encode(&Feedback {
                control: "fader.b.1".into(),
                value: 64
            }),
            vec![vec![0xB0, 28, 64]]
        );
        assert_eq!(
            d.encode(&Feedback {
                control: "encoder.b.top.1".into(),
                value: 64
            }),
            vec![vec![0xB0, 37, 64]]
        );
        assert_eq!(
            d.encode(&Feedback {
                control: "fader.10".into(),
                value: 64
            }),
            vec![vec![0xB0, 23, 64]]
        );
    }
}
