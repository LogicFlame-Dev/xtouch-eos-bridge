# Changelog

All notable changes to Eos Bridge. Versions follow [semantic versioning](https://semver.org).
1.x was the original Node.js X-Touch bridge (last release 1.0.9, archived on the `Archive---NodeJs` branch).

## 2.14.0 - 2026-12-21

### Added
- The OS title bar is gone: the app's top bar is the title bar. Drag it to move the
  window and double-click it to maximise. Windows and Linux get minimise, maximise and
  close buttons and resizable edges; macOS keeps its traffic lights over the bar.
- Runs in the background: closing the window hides it and the bridge keeps running.
  A tray icon (menu bar on macOS) has Show, Start/Stop bridge, Lock/Unlock surface and
  Quit. Left-click the icon to show the window (Windows). Turn it off under
  Setup > Startup. Quit still zeroes the motors first.
- Narrow windows drop the top bar pills' detail text so nothing overlaps.

### Build
- New default `tray` feature (tray-icon). Linux builds need `libgtk-3-dev`,
  `libayatana-appindicator3-dev` and `libxdo-dev`, or `--no-default-features`.

## 2.13.0 - 2026-12-21

### Added
- The surface lock follows the console: locking Eos (Shift+Escape, or a macro) locks the
  surface, and unlocking Eos unlocks it (`/eos/out/event/locked`). `follow_eos` in `[lock]`.
- Locking the surface can lock the console too, and unlocking it unlocks the console
  (`/eos/key/console_lockout`). `lock_eos` in `[lock]`; on in the default mappings.
- Both are checkboxes under Surface lock in Mapping options.

## 2.12.0 - 2026-12-20

### Added
- Surface lock. Press the mapping's lock sequence (each press within 3 s) to lock the
  surface; press it again to unlock. While locked, faders, pads, buttons and encoders
  do nothing, and motor faders still follow Eos.
  - Launchpad: the grid shows a padlock in an animated gradient (RGB SysEx on MK2, X,
    Mini MK3 and Pro MK3). Default sequence: top 8, 7, 6, 5.
  - X-Touch: a fader pushed while locked goes back to the Eos level when you let go,
    and the fader buttons blink. Default sequence: bank down, up, down, up.
  - Mapping options: record a new sequence from the surface, set the time between
    presses, and pick the gradient colours and speed. New `[lock]` table in `.eosmap`.
  - Lock or unlock from the new lock pill in the top bar.

### Fixed
- Launchpad virtual faders now show every level Eos sends. Levels under one pad's step
  (below 14%) used to leave the column dark, and other levels lit a pad too few.

## 2.11.0 - 2026-12-20

### Added
- Launchpad pad modes. A new "Pad mode" action switches the 8x8 grid from virtual faders
  to a quick-select page; tap the button again (or let go, for hold buttons) to go back.
  - Colour, focus, beam and intensity palettes and presets: each pad fires one, in Eos
    list order from the top-left. Colour palettes are coloured from their labels.
  - Fader pages: one pad per page, white for the current page, amber for pages that have
    something on them. Tap a pad to jump the faders to that page.
- Default Launchpad mapping: top 5 colour palettes, top 6 focus palettes, top 7 beam
  palettes (tap to toggle), top 8 fader pages (hold).
- The Pads card title shows the active mode. `--demo launchpad-mk2` can toggle modes.

### Notes
- Pages with content are found by stepping fader bank 2 through pages 1-64 in the
  background (about 10 s, at most every 30 s), using the fader labels Eos sends.

## 2.10.0 - 2026-12-20

### Added
- Launchpad bump buttons on the bottom row (faders 1-8) and the bottom side button
  (fader 9), amber, white while held. A bumped fader's pads light to the top.
- Virtual fader colours can be set in the Mapping editor: pick a pad, set "Fader colour"
  and "Top pad"; the change applies to every pad of that fader.

### Changed
- Default Launchpad mapping: virtual faders now use rows 2-8 (lowest pad = 0%, then
  in sevenths up to 100%), with bumps underneath.

## 2.9.0 - 2026-12-20

### Added
- Launchpad virtual faders, as in the original Node Launchpad bridge: each grid column
  is an Eos fader (bottom pad = 0%, then 25% ... 100%), the right-hand column is fader 9.
  Pads light blue up to the level with a red top pad, and follow Eos.
- New mapping action `{ strip = N }` for a column of pads (bottom to top), and
  descending control ranges such as `button.side.8..1`. "Fader pad" in the editor.
- Default Launchpad mapping matches the old layout: top buttons GO (green),
  STOP/BACK (red), bank down (orange), bank up (amber).
- Live view: a Pads card mirroring the Launchpad's lights; click a pad to press it.
- `--demo <device>` previews any surface, e.g. `--demo launchpad-mk2`.

### Changed
- Source formatted with `cargo fmt` (standard Rust style).

## 2.8.0 - 2026-12-20

### Added
- Live view: Playback card with the active cue (number, list, label), a progress bar
  and the next (pending) cue, for whichever cue list Eos has selected.

### Fixed
- Motor faders catch up after an X-Touch layer switch. The surface ignores motor values
  for the layer it isn't showing, so the bridge now re-sends every fader's Eos level when
  you switch layer (program change, or the first control you touch on the other layer)
  and every 1.5 s. Faders under or recently under a hand are left alone.

## 2.7.0 - 2026-12-20

### Added
- Layer B faders follow the selection: on a new selection they move to its levels
  from Eos (Intensity, Red, Green, ...), and drop to the bottom when nothing is
  selected. A fader under your hand is left alone. Layer B faders use layer A's calibration.

### Fixed
- Encoders could turn the wrong parameter (e.g. a gobo jump) after changing selection:
  Eos's encoder list from the previous selection is now dropped when the selection changes.
- A big jump in an encoder's value (layer switch, end of travel) is no longer sent as a
  turn. Layer B encoders are now re-centred like layer A's.
- Selection changes are detected even when the channel count stays the same.

## 2.6.0 - 2026-12-20

### Added
- X-Touch Compact layer B for the selected channels (default mapping):
  - Faders B1-B9 (CC 28-36): Intensity, Red, Green, Blue, White, Amber, Zoom, Edge, Iris.
    They only act while your hand is on them (touch CC 111-119), so faders moving by
    themselves on a layer change never change Eos.
  - Top encoders B1-B8 (CC 37-44): Colour wheel, Gobo, Gobo spin, Iris, Edge, Frost, Zoom, Intensity.
  - Right encoders B1-B4 (CC 45-48): Pan / Tilt (coarse + fine), as on layer A.
- New parameters for mappings: `color_wheel`, `gobo`, `gobo_rotate`, plus Eos names like
  `intens`, `red`, `iris`, `edge`, `frost`.
- Fader touch sensors (CC 101-109) now decide whether a fader was moved by hand or by
  its motor, once the surface has reported a touch.

### Changed
- Live view: each dial lists the controls that turn it, layer A first, then layer B
  (e.g. "T3 · T4 fine", "B: F1 · T8"). Layer B controls never get motor or LED values.

## 2.5.2 - 2026-12-20

### Fixed
- A slow motor fader (like fader 9) still climbing to Eos's level after start-up is no
  longer mistaken for a hand, so it no longer sends its half-way position back to Eos.
  A fader only counts as moved by hand once it moves away from where the motor was sent.
- The hue encoder turns the colour wheel (Color Select / Color Wheel / scroller) on
  fixtures that have no hue, such as movers with a colour wheel. Fixtures with hue still use hue.

## 2.5.1 - 2026-12-20

### Fixed
- Less fader lag: a burst of fader messages from the surface is handled in one go, and
  only the newest level per fader is sent to Eos (and the newest position per motor).
- Calibrated motor faders (like fader 9) are driven 2 steps inside their measured ends,
  so they no longer hunt up and down at the bottom when the bridge stops, or at 0%/100%.

## 2.5.0 - 2026-12-20

### Fixed
- Hue, saturation, CCT and zoom encoders now turn the wheels Eos itself lists for the
  selection (`/eos/out/active/wheel/<n>` -> `/eos/active/wheel/coarse|fine/<n>`), so they
  work whatever Eos calls the parameter. Falls back to the parameter name if the list hasn't arrived.
- Wheel ticks are sent as integers, as the Eos OSC dictionary specifies.
- Fixture-only encoders also count Eos's encoder list as "something selected", in case the
  channel count doesn't arrive.

### Added
- Live view: each parameter dial shows its value as Eos shows it, plus the encoders that
  turn it (e.g. TOP 3, TOP 4 FINE).

## 2.4.1 - 2026-12-20

### Fixed
- Linux: the logo now shows in the title bar, dock and task switcher. Wayland desktops
  ignore a window's own icon and use the menu entry's icon instead, so the app now
  installs its menu entry and icon for the current user (`~/.local/share`) when it starts.
- Rewrote the headless wait loop so rust-analyzer no longer shows false errors there.

## 2.4.0 - 2026-12-20

### Added
- Find Eos consoles on the network. Setup scans your local network (and this computer)
  for consoles answering on TCP port 3032 and lists them in a dropdown with their Eos version.
- "Enter IP manually..." option in the dropdown for consoles the scan can't see
  (other subnets, VPNs, firewalls). A ⟳ Scan button searches again.

## 2.3.0 - 2026-12-20

### Changed
- Pan, tilt, zoom, hue, saturation and CCT encoders now send relative wheel ticks
  (`/eos/wheel/coarse|fine/<param>`), like the console's own encoders. Values move on
  from where they are instead of jumping to a stored or guessed position.
- The first message from an encoder after a reset no longer counts as a turn.
- Absolute-mode encoders are re-centred before they reach an end stop, so they turn forever.
- The Mapping editor's encoder speed is now a simple Coarse / Fine choice.

### Added
- Encoder LED rings: lit when the encoder is active, dark when it is waiting for a
  fixture selection.

## 2.2.0 - 2026-12-20

### Added
- App logo, used for the window, taskbar and dock. It is embedded in the Windows `.exe`.
- Linux installer (`assets/install-linux.sh`) with a menu entry and icon, and
  macOS `.app` bundling through `cargo bundle`.
- About dialog (side bar, or click the logo).

### Fixed
- Licence metadata now matches the repository's MIT licence.

## 2.1.0 - 2026-12-20

### Added
- Per-fader calibration (Mapping > Mapping options > Calibrate faders). Motors are never
  driven past a fader's real end stops, and the fader's full travel maps to 0-100% in Eos.
  Stored as a `[travel]` section in the mapping file.

## 2.0.2 - 2026-12-20

### Fixed
- Selection detection: the bridge reads `/eos/out/active/chan` and polls `/eos/get/chans`.
  The old `/eos/get/selected/count` request isn't an Eos command, so the fixture-only
  encoders never activated.
- The bridge now sets the OSC user (`/eos/user`) on connect, so selection follows the
  chosen Eos user.

## 2.0.1 - 2026-12-20

### Fixed
- Motor faders no longer feed their own movement back to Eos, which made a fader hunt
  around its target.
- Motor faders no longer use pickup.
- A bump now restores the real level and not the motor's position.

### Removed
- Unused `inquire` dependency.

## 2.0.0 - 2026-12-20

Complete rewrite in Rust as a desktop app.

### Added
- Desktop app (egui) with Live, Mapping, Setup and Log screens, and a `--demo` preview mode.
- Hardware choice: Behringer X-Touch Compact, plus Novation Launchpad MK2, X, Mini MK3 and Pro MK3.
- User mappings in `.eosmap` (TOML) files, with a live editor and "Learn" mode.
- TCP connection to Eos (ports 3032 and 3037), so the bridge can run as a remote on another
  machine without setting an OSC TX IP in Eos.
- Subs, macros, any Eos key, command-line text and raw OSC as mappable actions.
- Headless mode (`--headless`) and Windows, macOS and Linux builds.

### Changed
- Quitting only zeroes the motor faders. Eos faders are left alone unless you enable it.

### Fixed (compared with 1.0.9)
- The console IP setting is now used. 1.x read `eos.host` while its config file set `eos.ip`.
- Late Eos echoes no longer fight a fader you are holding.
- Bumps keep the stored level when Eos echoes full back.
