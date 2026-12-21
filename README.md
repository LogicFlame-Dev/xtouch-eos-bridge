<div align="center">

<img src="assets/icon-256.png" alt="Eos Bridge logo" width="128">

# Eos Bridge

**Connect MIDI control surfaces to ETC Eos over OSC.**

Motor faders that follow the console, virtual faders on a Launchpad, palettes at your fingertips, and a surface lock that's linked to the desk.

![Version](https://img.shields.io/badge/version-2.35.4-f5a623)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-3b82f6)
![Rust](https://img.shields.io/badge/built%20with-Rust-b7410e)

<img src="docs/screenshots/live.png" alt="The Live view: X-Touch Compact faders with a Launchpad as the programming keypad" width="820">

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
| **Akai Fire** | **Shift → Alt → Shift → Alt** (within 3 s) |
| **Eos console** | **Shift + Escape**. The surface follows, both ways. |
| **App** | The 🔒 pill in the top bar, or the tray menu |
| **Two surfaces** | Either surface's sequence locks and unlocks both |

While locked, nothing on the surface does anything. Motor faders keep following Eos, and a fader that gets pushed goes back. Launchpad and Fire pads show a padlock in the lock gradient, and the Fire's screen shows LOCKED with the show name. Record your own sequence under **Mapping → Mapping options → Surface lock**.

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
| Top 5 + 6 together | Programming keypad on / off. While it shows, top 5 and 6 light green (pick the colour in Mapping options) and top 7 and 8 go dark |
| Top 8 (hold) | Fader page overview, tap a pad to jump |

</td></tr>
<tr><th colspan="2">Akai Fire</th></tr>
<tr valign="top"><td colspan="2">

| Control | Does |
| --- | --- |
| Pads, columns 1–10 | Virtual faders 1–10 (bottom to top: 0%, 50%, 75%, 100%) |
| Pads, columns 11–15, top row | Bump 1–5 |
| Pads, columns 11–15, second row | Bump 6–10 |
| Other pads in columns 11–16 | Macros 1–14 |
| Volume / Pan / Filter / Resonance knobs | Intensity / pan / tilt / zoom of the selection |
| Select knob | Fader page (push = Enter) |
| Play / Stop | GO / STOP-BACK |
| Pattern ▲▼, Grid ◀▶ | Fader page |
| Step / Note / Drum | Colour / focus / beam palettes (tap to toggle) |
| Perform (hold) | Fader page overview |
| Rec / Pattern / Browser | Record / Update / Clear |
| Shift + Clear (Browser or the keypad's Clear) | Clear everything: sneaks every channel with manual data back |
| Bank (mode button) | Programming keypad on / off. Number pad on the left; switch sides in Mapping options |
| Alt (in the keypad) | Attributes page: the selection's attributes from Eos (tap one to put it and the next three on the knobs, Pattern ▲▼ jump between groups like colour and gobo) and Eos's softkeys along the bottom (Grid ◀▶ or the corner pad = More SK). Alt again = keypad |
| Mode lights | Mixer = faders, User 1 = programming keypad, User 2 = palettes or page overview |
| Lights beside Mute 1–4 | Eos connection / cue waiting (flashes green) or fading (red) / channels selected / surface locked. Change them in Mapping options |
| Solo 1–4 | Highlight / Rem Dim / Home / Sneak |
| Screen | Page, selection, current and next cue with a progress bar; touch a knob to see its value; the command line in keypad mode; LOCKED and the show name (scrolling if long) when locked |

</td></tr>
</table>

---

## ✨ Features

- **Motor faders that behave.** Faders follow changes made on the console, never fight your hand, and come up at the right level after a page or layer change. Faders without motors use pickup so nothing jumps.
- **Scribble strips.** The Live view shows what Eos has on each fader (its label), like a console's fader names.
- **GO flashes green** on the Launchpad and Fire while a cue is waiting to go.
- **Bumps** flash a fader to full and put it back on release.
- **Fixture control.** Pan/tilt, zoom, colour and beam on encoders, using whatever wheels Eos lists for the selection, so it works with any fixture. The X-Touch's layer B puts the selection's intensity and colour mix on the faders.
- **Launchpad virtual faders.** Columns of pads light to the Eos level, with colours you choose per fader.
- **Akai Fire screen.** The Fire's OLED shows the fader page, selection, current and next cue, the value of any knob you touch, and the command line in keypad mode. When locked it shows LOCKED and the show name.
- **Akai Fire in the Live view.** The whole Fire is drawn as it sits on the desk, with every button, knob, light and the screen. Click anything to press it (click the Select dial to push it).
- **Akai Fire status lights.** The four little lights beside the mute buttons show Eos connection, a cue waiting or fading, channels selected and the surface lock. Pick what each one shows in Mapping options.
- **Programming keypad.** Turn the Launchpad or Fire grid into an old-style number pad with colour-coded Eos keys (Thru, @, Full, Out, Chan, Group, Cue, Record, Update, palettes and more). The command line shows in the app and on the Fire's screen. The layout lives in the mapping file (`when = "keypad"`), so you can change it.
- **Two surfaces at once.** Add a Fire or Launchpad as a programming surface beside your main one (Setup > Programming surface). It stays on the keypad, leaves the faders to the main surface, and locks with it: the lock sequence on either surface locks both. With two pad surfaces, pick which one runs the faders.
- **Quick-select pages.** Swap the Launchpad grid to colour, focus or beam palettes, presets, or an overview of every fader page.
- **Surface lock**, linked to the console's own lock.
- **Playback.** The current and next cue of the selected cue list, with progress.
- **Show and user.** The top bar shows the Eos user the bridge acts as (click to switch). Eos doesn't share user labels over OSC, so give users names in Setup. The show name comes from Eos, without the save timestamp.
- **Runs in the background.** Close the window while the bridge is running and it keeps going behind a tray icon. When it's stopped, closing quits.
- **Safe quit.** Motor faders go to zero; Eos faders are left alone unless you ask.
- **Your mappings.** Change anything in the app, learn controls by touching them, and keep a mapping per show.

| Two surfaces, locked together | Mapping editor |
| --- | --- |
| <img src="docs/screenshots/launchpad-locked.png" alt="Launchpad and Akai Fire locked together" width="400"> | <img src="docs/screenshots/mapping.png" alt="Mapping editor (X-Touch Compact)" width="400"> |

<img src="docs/screenshots/two-surfaces.png" alt="A Launchpad running the faders with an Akai Fire as the programming keypad" width="820">

<img src="docs/screenshots/akai-fire.png" alt="The Akai Fire in the Live view" width="820">

### Supported surfaces

| Surface | Status |
| --- | --- |
| Behringer X-Touch Compact | ✅ Tested |
| Novation Launchpad MK2 | ✅ Tested |
| Novation Launchpad X, Mini MK3, Pro MK3 | 🧪 Same mapping, not yet tested on hardware |
| Akai Fire | ✅ Tested |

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

While the bridge is running, closing the window hides it and the bridge keeps running. When the bridge is stopped, closing the window quits. Use the tray icon (menu bar on macOS) to show the window, start or stop the bridge, lock the surface, or quit. To make closing the window quit instead, untick *Keep the bridge running in the background* under **Setup → Startup**.

### Running on another computer

The bridge doesn't have to run on the Eos machine. Pick **TCP** in Setup and enter the console's IP: Eos sends its updates back over the same connection, so there's no OSC TX IP to set and no firewall port to open. [ETC: TCP port for OSC](https://support.etcconnect.com/ETC/Consoles/Eos_Family/Software_and_Programming/TCP_port_for_OSC_communication_with_Eos_Software)

UDP also works remotely: Eos's OSC TX IP must be the bridge computer's IP (Setup shows it, with a Copy button), and UDP 8081 must be allowed through its firewall.

### Command line

```text
eos-bridge                         open the app
eos-bridge --demo                  preview with animated sample data (no hardware needed)
eos-bridge --demo launchpad-mk2    the same, with a Launchpad (or akai-fire)
eos-bridge --demo xtouch-compact+akai-fire   with a Fire as the programming surface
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

# Optional: programming keypad (pads bound with when = "keypad")
[keypad]
chord = ["button.top.5", "button.top.6"]   # press together to show / hide it
side = "left"                  # Akai Fire: number pad on the "left" or "right"
color = "green"                # chord buttons' light while the keypad shows
keep_modes = false             # true = other mode buttons stay on with the keypad
```

On the Akai Fire, `lights` (a top-level key, before any `[table]`) picks what the four lights beside the mute buttons show, top first: `eos`, `cue`, `selection`, `lock`, `keypad` or `off`.

```toml
lights = ["eos", "cue", "selection", "lock"]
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
- `{ mode = "color_palettes" }`: switch the pad grid to a quick-select mode. Modes: `color_palettes`, `focus_palettes`, `beam_palettes`, `intensity_palettes`, `presets`, `pages`, `keypad`. Add `hold = true` to show it only while the button is held.

`when` limits a binding to `fixture_selected`, `nothing_selected` or `keypad` (only while the programming keypad is showing).

Any control the app doesn't name can be used as `cc.N` or `note.N`. See `mappings/` for the built-in defaults.

---

## 📦 Installing

### Installers

Download from **Releases** (each push to `rust-rewrite` publishes a pre-release tagged `v<version>-B`). Every push, also to `main`, builds them too: the **Rust build** run under **Actions** → **Artifacts** (needs a GitHub login, kept 30 days). They aren't code-signed yet, so the first start needs a nudge:

| OS | Installer | First start |
| --- | --- | --- |
| **Windows** | `EosBridge-Setup-<version>.exe`: installs for you (no admin), Start menu entry, optional desktop icon, uninstaller in Settings → Apps | SmartScreen says "Windows protected your PC": **More info** → **Run anyway**. |
| **macOS** (Apple Silicon and Intel) | `EosBridge-<version>-macos.dmg`: drag **Eos Bridge** onto **Applications** | Right-click **Eos Bridge** → **Open** → **Open**. If macOS still refuses: System Settings → Privacy & Security → **Open Anyway**. Still flashing in the Dock? See [Mac won't open it](#mac-wont-open-it). |
| **Linux** (Debian, Ubuntu, Mint…) | `eos-bridge_<version>_amd64.deb`: `sudo apt install ./eos-bridge_<version>_amd64.deb` | From the app menu. |

**Updates:** the app checks Releases every few hours and shows a green **⬆ Update** pill in the top bar when a newer build is out (click it for the notes and the installer). Turn it off, or leave out test builds, under Setup → Startup and updates. The repository needs to be public for this.

Just the program, no install: `eos-bridge-windows.zip`, `eos-bridge-macos.zip`, `eos-bridge-linux.tar.gz` (any Linux; it adds itself to the app menu, and the tray icon needs `libayatana-appindicator3-1`). The installer scripts are in `installer/`.

#### Mac won't open it

On some Macs (seen on an Intel MacBook Pro running macOS 15), Gatekeeper keeps blocking the unsigned app: it flashes in the Dock and closes, and **Open Anyway** never sticks. Until the app is signed and notarised, make a small launcher once. Open Terminal and paste:

```bash
osacompile -o "/Applications/Eos Bridge Launcher.app" -e 'do shell script quoted form of "/Applications/Eos Bridge.app/Contents/MacOS/eos-bridge" & " > /dev/null 2>&1 &"'
```

Then open **Eos Bridge Launcher** from Applications or Launchpad (it can live in the Dock). The launcher is built on your own Mac, so macOS trusts it, and it starts Eos Bridge directly. It has a plain script icon; Eos Bridge's own icon still shows in the Dock while it runs.

### From source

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

To get automatic builds, move `ci/rust-build.yml` to `.github/workflows/`. Every push to `main` or `rust-rewrite` then builds Windows, macOS and Linux binaries, downloadable from the workflow run on GitHub (or run it by hand from the Actions tab).

### Code layout

```text
src/
  main.rs            CLI flags, headless mode
  engine.rs          bridge behaviour (pickup, motors, bumps, paging, encoders) + runner
  engine_modes.rs    Launchpad pad modes (palettes, fader page overview)
  engine_lock.rs     surface lock and the padlock animation
  engine_screen.rs   when to redraw and send the Akai Fire screen
  engine_lights.rs   Akai Fire status lights
  screen.rs          draws the 128 x 64 status screen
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
