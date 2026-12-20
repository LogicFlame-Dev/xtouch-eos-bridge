# Eos Bridge (Rust)

A desktop app that connects MIDI control surfaces to ETC Eos over OSC. It is the Rust rewrite of the original Node.js X-Touch bridge (still available on the `main` branch).

Supported surfaces:

- **Behringer X-Touch Compact**: same behaviour as the Node version
- **Novation Launchpad MK2, X, Mini MK3 and Pro MK3**: starter mapping. The SysEx and button layout come from Novation's docs and haven't been tested on hardware yet.
- **Akai Fire**: coming soon

## What it does

- 10 Eos faders (motorised faders 1–9 plus "fader 10" on CC 23), with pickup so faders without motors don't jump
- Motors follow changes made on the console. Late echoes from Eos are ignored while you're holding a fader, so the motor doesn't fight your hand.
- Bump buttons flash a fader to full and restore it on release, even if Eos echoes the full level back in the meantime
- Fader paging, with the page shown on the encoder LED ring
- Coarse and fine pan/tilt, plus zoom, hue, saturation and CCT on the top row (top row only while fixtures are selected)
- GO, STOP/BACK, subs, macros, any Eos key, command-line text or raw OSC
- **Safe quit:** motor faders go to zero. Eos faders are left alone unless you turn on "Also set Eos faders to zero" under Mapping options.

## Using the app

Run `eos-bridge` (on Windows, `eos-bridge.exe`).

- **Setup:** pick your surface and MIDI ports (or press *Auto-detect*), then enter the Eos IP and ports. Everything saves automatically.
- **Live:** shows fader strips, the selection and its parameters, surface activity, and Eos online/offline status.
- **Mapping:** click a control to change what it does. To add a control, press **Learn new** and touch it on the surface. Edits apply immediately. Use *Save as* to keep them as a named mapping, for example one per show.
- **Log:** everything the bridge has done this session.

**Connecting to Eos.** With **TCP**, enter the console's IP and you're done.

With **UDP** (the Node version's method), go to **Setup > System > Show Control > OSC** in Eos, turn on OSC RX and TX, and set:

- OSC RX port: `8082`
- OSC TX port: `8081`
- OSC TX IP: the computer running the bridge (`127.0.0.1` if it's the same machine)

### Running on another computer (remote)

The bridge doesn't have to run on the Eos machine. A Linux, Windows or Mac machine on the same network works too. Pick **TCP (remote)** in Setup and enter the console's IP.

The bridge connects to Eos's built-in OSC TCP server on port 3032, and Eos sends its updates back over that same connection. That means you don't have to set an OSC TX IP in Eos, and you don't need to open any firewall ports on the bridge computer. If you use TCP SLIP (port 3037) instead, turn on *Third Party OSC* under Setup > Device Settings > Network > Interface Protocols (in the Shell before Eos 3.3). [ETC: TCP port for OSC](https://support.etcconnect.com/ETC/Consoles/Eos_Family/Software_and_Programming/TCP_port_for_OSC_communication_with_Eos_Software)

UDP mode also works remotely. In that case Eos's OSC TX IP must be the bridge computer's IP (Setup shows it, with a Copy button), and UDP 8081 must be allowed through that computer's firewall.

On Linux the MIDI ports are ALSA ports. To build from source you need `libasound2-dev` (Debian/Ubuntu) or `alsa-lib-devel` (Fedora).

Command-line options:

```text
eos-bridge --demo              preview the UI with animated sample data (no hardware needed)
eos-bridge --headless          run with saved settings and no window (Ctrl+C quits safely)
eos-bridge --list-ports        list MIDI ports and supported surfaces
eos-bridge --export-mapping xtouch-compact my-show.eosmap
```

Settings and mappings are stored in:

- Windows: `%APPDATA%\LogicFlame\Eos Bridge\config\`
- macOS: `~/Library/Application Support/dev.LogicFlame.Eos-Bridge/`

## Mapping files (`.eosmap`)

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
control = "pad.1.1"            # Launchpad
action = { macro = 5 }
color = "green"
color_active = "white"
```

Available actions:

- `"go"`, `"stop"`, `"bank_up"`, `"bank_down"`
- `{ fader = N }` and `{ bump = N }`
- `{ key = "name" }` (any Eos key)
- `{ param = "pan", step = 0.015 }`
- `{ sub = N }` and `{ macro = N }`
- `{ cmd = "Chan 1 Full Enter" }`
- `{ osc = "/eos/...", args = [...] }`

Any control the app doesn't name can be used as `cc.N` or `note.N`. See `mappings/` for the built-in defaults.

## Installing

- **Windows:** run `cargo build --release`. `target/release/eos-bridge.exe` has the logo built in, so it shows in Explorer and on the taskbar. Pin it to Start or the taskbar like any other app.
- **Linux:** run `./assets/install-linux.sh`. It builds the app, installs it to `~/.local/bin`, and adds the icon and a menu entry. The taskbar and dock need the menu entry to show the logo, especially on Wayland.
- **macOS:** run `cargo install cargo-bundle`, then `cargo bundle --release`. That produces `target/release/bundle/osx/Eos Bridge.app` with the logo. Drag it to Applications.

The logo lives in `assets/` as PNGs and `icon.ico`.

## Building

You need Rust from <https://rustup.rs>. Then:

```bash
cargo run --release            # build and start the app
cargo test                     # run the tests
```

To get automatic builds, move `ci/rust-build.yml` to `.github/workflows/`. After that, every push to `rust-rewrite` builds Windows, macOS and Linux binaries. You can download them from the workflow run on GitHub.

## Code layout

```text
src/
  main.rs            CLI flags, headless mode
  ui/about.rs        About dialog
  engine.rs          all bridge behaviour (pickup, motors, bumps, paging, encoders) + runner
  eos.rs             OSC over UDP: commands and parsing of what Eos sends back
  mapping.rs         .eosmap format: parsing, ranges, validation, saving
  settings.rs        app settings and where files live
  midi.rs            MIDI ports (midir: WinMM / CoreMIDI / ALSA)
  devices/           one driver per surface family
  ui/                the egui app (theme, widgets, Live / Mapping / Setup screens)
mappings/            built-in default mappings
```

To add a surface, write a driver in `devices/` (most surfaces only need a table of named controls; see `xtouch_compact.rs`), add a default mapping, and register it in `devices/mod.rs`.
