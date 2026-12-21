<div align="center">

<img src="assets/icon-256.png" alt="Eos Bridge logo" width="128">

# Eos Bridge

**Connect MIDI control surfaces to ETC Eos over OSC.**

Motor faders that follow the console, virtual faders on a Launchpad, palettes at your fingertips, and a surface lock that's linked to the desk.

![Version](https://img.shields.io/badge/version-2.14.0-f5a623)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-3b82f6)
![Rust](https://img.shields.io/badge/built%20with-Rust-b7410e)

<img src="docs/screenshots/live.png" alt="The Live view" width="820">

</div>

---

## ⚡ Quick reference

### Network ports

| What | Port | Notes |
| --- | --- | --- |
| **TCP** (recommended) | `3032` | Bridge connects to Eos. Nothing to set on the console. |
| TCP SLIP | `3037` | Needs *Third Party OSC* turned on in Eos. |
| UDP, bridge → Eos | `8082` | Eos **OSC RX port** |
| UDP, Eos → bridge | `8081` | Eos **OSC TX port**. Set OSC TX IP to the bridge computer (`127.0.0.1` on the same machine). |

### Locking

| Where | How to lock / unlock |
| --- | --- |
| **Launchpad** | Top row, right to left: **8 → 7 → 6 → 5** (within 3 s) |
| **X-Touch Compact** | **Page down → page up → page down → page up** (the note 49 / 50 buttons, within 3 s) |
| **Eos console** | **Shift + Escape**. The surface follows, both ways. |
| **App** | The 🔒 pill in the top bar, or the tray menu |

While locked, nothing on the surface does anything. Motor faders keep following Eos, and a fader that gets pushed goes back. Record your own sequence under **Mapping → Mapping options → Surface lock**.

### Default controls

<table>
<tr><th>X-Touch Compact</th><th>Launchpad MK2</th></tr>
<tr valign="top"><td>

| Control | Does |
| --- | --- |
| Faders 1–9 + main | Eos faders 1–10 |
| Fader buttons | Bump 1–9 |
| Note 54 / note 53 buttons | GO / STOP-BACK |
| Note 49 / note 50 buttons | Fader page down / up |
| Right encoders | Pan, tilt (coarse, fine) |
| Top encoders | Zoom, hue, saturation, CCT |
| **Layer B** faders | Intensity, R, G, B, W, A, zoom, edge, iris |
| **Layer B** encoders | Colour wheel, gobo, gobo rotate, iris, edge, frost… |

</td><td>

| Control | Does |
| --- | --- |
| Grid columns 1–8 | Virtual faders 1–8 |
| Side column | Virtual fader 9 |
| Bottom row + bottom side | Bump 1–9 |
| Top 1 / 2 | GO / STOP-BACK |
| Top 3 / 4 | Fader page down / up |
| Top 5 / 6 / 7 | Colour / focus / beam palettes (tap to toggle) |
| Top 8 (hold) | Fader page overview, tap a pad to jump |

</td></tr>
</table>

---

## ✨ Features

- **Motor faders that behave.** Faders follow changes made on the console, never fight your hand, and come up at the right level after a page or layer change. Faders without motors use pickup so nothing jumps.
- **Bumps** flash a fader to full and put it back on release.
- **Fixture control.** Pan/tilt, zoom, colour and beam on encoders, using whatever wheels Eos lists for the selection, so it works with any fixture. The X-Touch's layer B puts the selection's intensity and colour mix on the faders.
- **Launchpad virtual faders.** Columns of pads light to the Eos level, with colours you choose per fader.
- **Quick-select pages.** Swap the Launchpad grid to colour, focus or beam palettes, presets, or an overview of every fader page.
- **Surface lock**, linked to the console's own lock.
- **Playback.** The current and next cue of the selected cue list, with progress.
- **Runs in the background.** Close the window and the bridge keeps going behind a tray icon.
- **Safe quit.** Motor faders go to zero; Eos faders are left alone unless you ask.
- **Your mappings.** Change anything in the app, learn controls by touching them, and keep a mapping per show.

| Launchpad, locked | Mapping editor |
| --- | --- |
| <img src="docs/screenshots/launchpad-locked.png" alt="Launchpad locked" width="400"> | <img src="docs/screenshots/mapping.png" alt="Mapping editor" width="400"> |

### Supported surfaces

| Surface | Status |
| --- | --- |
| Behringer X-Touch Compact | ✅ Tested |
| Novation Launchpad MK2 | ✅ Tested |
| Novation Launchpad X, Mini MK3, Pro MK3 | 🧪 Same mapping, not yet tested on hardware |
| Akai Fire | 🔜 Coming soon |

---

## 🚀 Getting started

1. **Install** (see [Installing](#-installing)) and open **Eos Bridge**.
2. **Setup:** pick your surface and its MIDI ports (or press *Auto-detect*).
3. **Connect to Eos:** choose **TCP** and pick your console from the list or type its IP. For UDP, set the Eos ports from the [table above](#network-ports) under *Setup > System > Show Control > OSC*.
4. Press **▶ START**.

### The app

- **Live:** fader strips, the selection and which encoder controls what, the current cue, the Launchpad pads (click one to press it), and surface activity.
- **Mapping:** click a control to change it, or press **Learn new** and touch one on the surface. Edits apply immediately; *Save as* keeps them as a named mapping. *Mapping options* has fader calibration, quit behaviour and the surface lock.
- **Setup:** surface, ports, Eos connection, start-up and background options.
- **Log:** everything the bridge has done this session.

### Running in the background

Closing the window hides it and the bridge keeps running. Use the tray icon (menu bar on macOS) to show the window, start or stop the bridge, lock the surface, or quit. To make closing the window quit instead, untick *Keep running in the background* under **Setup → Startup**.

### Running on another computer

The bridge doesn't have to run on the Eos machine. Pick **TCP** in Setup and enter the console's IP: Eos sends its updates back over the same connection, so there's no OSC TX IP to set and no firewall port to open. [ETC: TCP port for OSC](https://support.etcconnect.com/ETC/Consoles/Eos_Family/Software_and_Programming/TCP_port_for_OSC_communication_with_Eos_Software)

UDP also works remotely: Eos's OSC TX IP must be the bridge computer's IP (Setup shows it, with a Copy button), and UDP 8081 must be allowed through its firewall.

### Command line

```text
eos-bridge                         open the app
eos-bridge --demo                  preview with animated sample data (no hardware needed)
eos-bridge --demo launchpad-mk2    the same, with a Launchpad
eos-bridge --headless              run with saved settings and no window (Ctrl+C quits safely)
eos-bridge --list-ports            list MIDI ports and supported surfaces
eos-bridge --export-mapping xtouch-compact my-show.eosmap
```

### Where files live

| OS | Settings and mappings |
| --- | --- |
| Windows | `%APPDATA%\LogicFlame\Eos Bridge\config\` |
| macOS | `~/Library/Application Support/dev.LogicFlame.Eos-Bridge/` |
| Linux | `~/.config/eosbridge/` |

---

## 🗺️ Mapping files (`.eosmap`)

A mapping file is TOML. You can edit it in the app or by hand. Ranges like `fader.1..10` expand to one binding per control.

```toml
format = 1
name = "My show"
device = "xtouch-compact"

[[bind]]
control = "fader.1..10"
action = { fader = "1..10" }

[[bind]]
control = "note.54"
action = "go"

[[bind]]
control = "encoder.top.1"
action = { param = "zoom", step = 0.02 }
when = "fixture_selected"

[[bind]]
control = "pad.2..8.1"         # Launchpad: a column of pads as fader 1
action = { strip = 1 }
color = "blue"                 # lit pads
color_active = "red"           # top pad

[[bind]]
control = "button.top.8"
action = { mode = "pages", hold = true }

# Optional: lock the surface with a button sequence
[lock]
sequence = ["button.top.8", "button.top.7", "button.top.6", "button.top.5"]
window_ms = 3000               # time allowed between presses
colors = ["#ff2a6d", "#7b2cff", "#05d9e8"]   # padlock gradient
speed = 0.4                    # gradient cycles per second
follow_eos = true              # lock/unlock with the console
lock_eos = true                # locking here locks the console too
```

Available actions:

- `"go"`, `"stop"`, `"bank_up"`, `"bank_down"`
- `{ fader = N }` and `{ bump = N }`
- `{ key = "name" }` (any Eos key)
- `{ param = "pan", step = 0.015 }`
- `{ sub = N }` and `{ macro = N }`
- `{ cmd = "Chan 1 Full Enter" }`
- `{ osc = "/eos/...", args = [...] }`
- `{ strip = N }`: a range of pads that together make fader N (add `step`/`steps` to set levels by hand)
- `{ mode = "color_palettes" }`: switch the pad grid to a quick-select mode. Modes: `color_palettes`, `focus_palettes`, `beam_palettes`, `intensity_palettes`, `presets`, `pages`. Add `hold = true` to show it only while the button is held.

Any control the app doesn't name can be used as `cc.N` or `note.N`. See `mappings/` for the built-in defaults.

---

## 📦 Installing

| OS | How |
| --- | --- |
| **Windows** | `cargo build --release`. `target/release/eos-bridge.exe` has the logo built in; pin it to Start or the taskbar. |
| **macOS** | `cargo install cargo-bundle`, then `cargo bundle --release`. Drag `target/release/bundle/osx/Eos Bridge.app` to Applications. |
| **Linux** | `./assets/install-linux.sh` builds and installs to `~/.local/bin`, with the icon and a menu entry. |

**Linux build packages** (Debian/Ubuntu):

```bash
sudo apt install libasound2-dev libgtk-3-dev libayatana-appindicator3-dev libxdo-dev
```

The last three are for the tray icon. To build without it: `cargo build --release --no-default-features`. MIDI ports on Linux are ALSA ports.

## 🛠️ Building

You need Rust from <https://rustup.rs>.

```bash
cargo run --release      # build and start the app
cargo test               # run the tests
```

To get automatic builds, move `ci/rust-build.yml` to `.github/workflows/`. Every push to `rust-rewrite` then builds Windows, macOS and Linux binaries, downloadable from the workflow run on GitHub.

### Code layout

```text
src/
  main.rs            CLI flags, headless mode
  engine.rs          bridge behaviour (pickup, motors, bumps, paging, encoders) + runner
  engine_modes.rs    Launchpad pad modes (palettes, fader page overview)
  engine_lock.rs     surface lock and the padlock animation
  eos.rs             OSC commands and parsing of what Eos sends back
  discover.rs        finding Eos consoles on the network
  mapping.rs         .eosmap format: parsing, ranges, validation, saving
  settings.rs        app settings and where files live
  midi.rs            MIDI ports (midir: WinMM / CoreMIDI / ALSA)
  desktop_entry.rs   Linux menu entry and icon
  devices/           one driver per surface family
  ui/                the egui app (theme, widgets, screens, title bar, tray)
mappings/            built-in default mappings
```

To add a surface, write a driver in `devices/` (most surfaces only need a table of named controls; see `xtouch_compact.rs`), add a default mapping, and register it in `devices/mod.rs`.

---

<div align="center">

Made by **LogicFlame** · Rust rewrite of the original Node.js X-Touch bridge (archived on the [`Archive---NodeJs`](../../tree/Archive---NodeJs) branch) · [Changelog](CHANGELOG.md)

</div>
