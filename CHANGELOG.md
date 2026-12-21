# Changelog

All notable changes to Eos Bridge. Versions follow [semantic versioning](https://semver.org).
1.x was the original Node.js X-Touch bridge (last release 1.0.9, archived on the `Archive---NodeJs` branch).

## 2.35.4 - 2026-12-21

### Changed
- README: new mapping editor screenshot (X-Touch Compact, current options).
- Top bar shortens its pills below 1650 px wide (they ran under STOP on
  1500 px windows now that the user pill is there).
- Preview mode with one surface no longer adds the programming surface from
  saved settings.

## 2.35.3 - 2026-12-21

### Changed
- README screenshots show two surfaces: X-Touch Compact with a Launchpad
  keypad, Launchpad with an Akai Fire keypad, and both locked together.
- Top bar: with two surfaces the pills shorten sooner, so they no longer run
  under the STOP button on mid-size windows.
- Preview mode (`--demo a+b`) shows the Launchpad keypad's top-row lights.

## 2.35.2 - 2026-12-21

### Changed
- macOS: READ ME FIRST and README explain what to do when Gatekeeper keeps
  blocking the unsigned app (it flashes in the Dock and "Open Anyway" never
  sticks): a one-line Terminal command makes an "Eos Bridge Launcher" app on
  your own Mac that starts it. Found on an Intel MacBook Pro with macOS 15.
  The real fix is Developer ID signing and notarisation, for later.

## 2.35.1 - 2026-12-21

### Changed
- Scribble strips: a name too long for its box rests for a moment, then
  scrolls slowly round (each fader a little out of step with the next).

## 2.35.0 - 2026-12-21

### Added
- Scribble strips in the Live view: each fader shows what Eos has on it
  (the fader's label, e.g. "Cue 1/1" or a sub's name), updated on page
  changes. Hover for the full name.
- Launchpad programming keypad lights: while the keypad shows, the chord
  buttons (top 5 and 6) light in their own colour (green by default,
  `[keypad] color`, or Mapping options), and the other mode buttons (top 7
  beam palettes, top 8 fader pages) go dark and do nothing until
  the keypad is hidden. `[keypad] keep_modes = true` keeps them working.
  The lock sweep (top 8-5) still works on the keypad.

## 2.34.1 - 2026-12-21

### Changed
- The repository is now `LogicFlame-Dev/eos-bridge` (was `xtouch-eos-bridge`):
  update check, About box, Windows installer and .deb homepage point there.

## 2.34.0 - 2026-12-21

### Added
- Update notifications: the app checks the GitHub releases page in the
  background (at start, then every 6 hours; 30 minutes after a failed try,
  e.g. on an offline show network). When a newer build is out, a green
  "⬆ Update" pill appears in the top bar with the release notes, a button for
  this system's installer, the release page, and "Skip this version".
- Setup > Startup and updates: turn the check off, include or leave out test
  builds (pre-releases), "Check now" with the last result.
- The repository is read from `repository` in Cargo.toml, so a renamed repo
  only needs that line changed.

### Changed
- About lists the Akai Fire and shows the repository from Cargo.toml.

## 2.33.0 - 2026-12-21

### Added
- Installers, built by the GitHub workflow and attached to each pre-release
  (not code-signed yet):
  - Windows: `EosBridge-Setup-<version>.exe` (Inno Setup). Installs for the
    current user without admin (or for all users), Start menu entry,
    optional desktop icon, uninstaller, offers to start the app.
  - macOS: `EosBridge-<version>-macos.dmg` with `Eos Bridge.app` (Apple
    Silicon and Intel, with its icon) to drag onto Applications.
  - Linux: `eos-bridge_<version>_amd64.deb` for Debian, Ubuntu and friends,
    with menu entry and icons.
- Scripts in `installer/` (windows, macos, linux).

### Changed
- Linux: when installed from the .deb, the app no longer adds its own menu
  entry in your home folder (the system one is there).
- READ ME FIRST.txt and README cover the installers.

## 2.32.0 - 2026-12-21

### Added
- Surfaces reconnect by themselves. If a surface is unplugged or its USB
  drops, the bridge keeps running (Eos stays connected), says so in the log
  and the top bar ("Unplugged, waiting"), and checks every second. When it's
  back, it's set up again with everything it showed before: lights, pad mode,
  screen, lock and motor positions as Eos has them now. Works for the main
  and the programming surface, also when the port's number changes after
  replugging (ALSA's "40:0" -> "44:0", Windows' "2- " prefix).
- A programming surface that isn't plugged in when the bridge starts joins in
  as soon as it is (no restart needed).

## 2.31.9 - 2026-12-21

### Added
- Builds from the rust-rewrite branch are published under Releases as a
  pre-release, tagged `v<version>-B` (e.g. `v2.31.9-B`), with the Windows,
  macOS and Linux downloads. No GitHub login needed and they don't expire.
  Pushing the same version again replaces its downloads.

## 2.31.8 - 2026-12-21

### Changed
- GitHub build uses `actions/checkout@v6` and `actions/upload-artifact@v6`
  (Node 24), clearing the Node 20 deprecation warning.

## 2.31.7 - 2026-12-21

### Added
- Test builds say what they are: each download has a `READ ME FIRST.txt`
  (the actual program, not an installer, which comes later; how to get past
  the unsigned-app warning), and the build's summary page on GitHub says the
  same.

## 2.31.6 - 2026-12-21

### Changed
- GitHub build (`ci/rust-build.yml`) makes test builds someone else can run:
  Windows `.exe`, one macOS download for Apple Silicon and Intel (the retired
  `macos-13` runner is gone), and Linux built on Ubuntu 22.04 with the tray
  icon's packages installed (the Linux build failed without them). Kept for 30
  days. README: "Test builds" explains downloading and first start.

## 2.31.5 - 2026-12-21

### Changed
- Live view, Fire attributes page: the pads show the attribute and softkey
  names, the knobs show which attribute each one turns and its value, and
  Pattern / Grid say what they do there.

## 2.31.4 - 2026-12-21

### Added
- Log: "Eos attributes: 1 Intens, 2 Pan, ..." and "Eos softkeys: 1 Fan, ..."
  whenever the names Eos sends change (and once a few seconds after starting,
  even if Eos sent none).

### Fixed
- With a programming surface, terminal log lines are no longer printed two or
  three times (Connected to Eos, Console locked, the user list...).

## 2.31.3 - 2026-12-21

### Fixed
- Live view: the Fire beside a Launchpad keeps its screen in line with the
  knobs whenever there's room, scaling down to fit. It only splits onto two
  rows when the window is too narrow for that.

## 2.31.2 - 2026-12-21

### Changed
- "Ready when you are" lists the programming surface too: main surface,
  programming surface and console, each with its device, MIDI port and
  mapping. A programming surface that isn't plugged in shows a warning, not an
  error, because the bridge starts without it.

## 2.31.1 - 2026-12-21

### Fixed
- Live view: the full-size Fire keeps its screen, Browser, Select and Grid in
  line with the knobs again. When the window is narrow the whole top row
  shrinks to fit instead of wrapping onto a second line.

## 2.31.0 - 2026-12-21

### Added
- Akai Fire attributes page: in the programming keypad, ALT flips the pads to
  the selected lights' attributes, as Eos lists them on its encoders, coloured
  by group (intensity yellow, position blue, colour magenta, gobo / effects
  green, shutters orange, beam cyan). Tap one to put it and the next three on
  the 4 knobs (shown white). Pattern up / down move the knobs to the previous /
  next group. The bottom row shows Eos's softkeys (Fan and so on) from
  `/eos/out/softkey/<n>`; tapping one presses it. Grid left / right or the
  corner pad press More SK. ALT again goes back to the keypad.
- Mappings: `{ mode = "attributes" }` action.

## 2.30.1 - 2026-12-21

### Changed
- Live view, Launchpad beside a Fire: the pads card is only as wide as the
  Launchpad grid, and the Fire gets the rest of the width.

## 2.30.0 - 2026-12-21

### Added
- Akai Fire: SHIFT + Clear (BROWSER, or the Clear pad on the programming
  keypad) wipes the programmer: `Select_Manual Sneak Enter` sends every channel
  with manual data back to its cue or home values. Works with the Fire on its
  own and as the programming surface.
- Mappings: `shift = true` on a binding makes it work only while SHIFT is
  held, replacing the control's usual job. Also a checkbox in the mapping
  editor on surfaces with a SHIFT button.

### Changed
- Live view: with a Launchpad as the main surface and a Fire as the
  programming surface, the Launchpad pads and a compact Fire sit side by side.
  The command line under the Fire scrolls sideways and keeps the end in view
  when it's longer than the box.

## 2.29.0 - 2026-12-21

### Changed
- Live view: Playback and Surface activity sit beside the faders, and the
  faders card is sized to fit every fader when there's room. Activity shows the
  8 latest controls and wraps properly.
- Akai Fire programming keypad: blank columns between the groups so it's less
  cramped (number pad block | Chan Group Cue Sub | palettes, presets, macros |
  Record ... Highlight). With the number pad on the right, the gap goes between
  the other keys and the number pad.

### Fixed
- A Launchpad no longer shows a leftover Fire screen in the Live view after
  switching surfaces; starting the bridge clears the previous surface's screen,
  lights, pads and activity.

## 2.28.2 - 2026-12-21

### Changed
- The close button only hides the window to the tray while the bridge is
  running. When it's stopped, closing quits the app as normal.

## 2.28.1 - 2026-12-21

### Changed
- Dashboard with two surfaces:
  - The top bar shows both ("X-Touch Compact + Fire"), amber if the keypad
    surface isn't connected; hover for details.
  - The Live view names the main surface on its faders / pads card, and the
    programming surface has its own card.
  - Surface activity shows touches from both surfaces, and which one was last.
  - The footer shows both mappings.
- The programming surface drops the main surface's jobs from its mapping
  (faders, fader pads, bumps, fader page), so those buttons stay dark on the
  hardware and show as not mapped in the app.

### Fixed
- Two pad grids in the Live view no longer clash (egui widget id warnings).

## 2.28.0 - 2026-12-21

### Added
- Programming surface: run an Akai Fire or Launchpad as a programming keypad
  beside the main surface (an X-Touch, or another pad surface), on the same Eos
  connection. Set it up under Setup > Programming surface.
  - It always shows the keypad. Mode buttons can still call up palettes, then
    it goes back to the keypad instead of faders.
  - It leaves faders, bumps and the fader page to the main surface.
  - GO, Stop, Record, the knobs and the rest of its buttons work as usual.
  - Either surface's lock sequence locks both, and both follow the console lock.
  - With two pad surfaces, "Make this the main surface" swaps which one runs
    the faders.
  - The Live view shows it in its own card; click its pads and buttons there.
  - If it isn't plugged in, the main surface starts anyway and the log says why.
- `--demo xtouch-compact+akai-fire` previews a main and programming surface.

### Changed
- README: the Akai Fire is now listed as tested.

## 2.27.1 - 2026-12-21

### Changed
- README brought up to date for the Akai Fire: mode lights, status lights,
  locked screen and padlock, Select push, keypad settings (`[keypad]`,
  `lights`, `when = "keypad"`), user names, and a Live view screenshot.
- `ci/rust-build.yml` also builds on pushes to `main`.

## 2.27.0 - 2026-12-21

### Added
- Setup: a "User name" box for the selected Eos user. Eos doesn't send user
  labels over OSC (its user list only has each user's console type and computer
  name), so the name you type ("Scott M | LogicProductions") is what the app
  shows in the user dropdown and the top-bar pill. Saved in the app settings.

### Changed
- Without a typed name, users show as "User 1: Scotts-SmackBoo (ETCnomad)",
  from the console Eos reports.
- Akai Fire mode lights: Mixer lights for faders, User 1 for the programming
  keypad, User 2 for palettes and the page overview; Channel stays off. The Live
  view now lights the same ones (it showed Channel).

### Removed
- The guessed `/eos/get/user/count` and `/eos/get/user/index/<n>` requests. Eos
  doesn't answer them.

## 2.26.0 - 2026-12-21

### Changed
- Akai Fire lock: the scrolling "LOCKED" banner was too busy. The pads now show
  a still padlock in the middle of the grid (shackle, closed body, keyhole) with
  the lock gradient flowing through it, like the Launchpad's.

## 2.25.1 - 2026-12-21

### Changed
- Akai Fire lock banner uses the configured lock gradient instead of a fixed
  rainbow.

## 2.25.0 - 2026-12-21

### Changed
- Akai Fire lock: instead of a padlock squeezed into the 4 rows (it was cut off
  at the bottom), the pads scroll a small padlock and "LOCKED" from right to
  left in rainbow colours. Launchpads keep their gradient padlock.

## 2.24.0 - 2026-12-21

### Added
- Akai Fire status lights: the four lights between the mute buttons and the pads
  now show, top to bottom, the Eos connection (green, red when it drops, dull red
  before Eos answers), the cue (flashes green while one is waiting, red while it
  fades), channels selected (green) and the surface lock (red). Pick what each
  light shows in Mapping options, or with `lights = [...]` in the `.eosmap`
  (`eos`, `cue`, `selection`, `lock`, `keypad`, `off`). The Live view draws them.

### Changed
- Live view, Akai Fire: the separate PUSH button is gone. Click the Select dial
  to push it, and the whole dial flashes while it's pushed, on screen or on the
  desk.

## 2.23.1 - 2026-12-21

### Changed
- Live view, Akai Fire: the screen now sits between Pattern ▲▼ and Browser, as on
  the real unit, and the top row is lined up along its top edge.

## 2.23.0 - 2026-12-21

### Added
- GO buttons flash green while Eos has a cue waiting to go (between a GO
  binding's `color` and `color_active`). Launchpad: dark / bright green. Fire PLAY:
  dull / bright green. The X-Touch is left as it was.
- Live view: the Akai Fire is drawn as it looks on the desk, with every button.
  The top row has the mode button and Channel / Mixer / User lights, the screen,
  the 4 knobs, Pattern ▲▼, Browser, the Select knob and Grid ◀▶. The mute buttons
  sit beside the pads, and Step / Note / Drum / Perform, Shift / Alt and the
  transport run along the bottom. Click any of them to press it.

### Fixed
- Fire button lights use the colours each LED really has. PLAY and PATTERN are
  yellow / green; Step, Note, Drum, Perform, Shift and Rec are yellow / red. PLAY
  showed dull yellow instead of green.

## 2.22.2 - 2026-12-21

### Fixed
- User names: the user list Eos sends (`/eos/get/userlist`) only names the
  console each user is on, not the user. The bridge now also reads each user's
  label from the show (`/eos/get/user/count` and `/eos/get/user/index/<n>`, the
  same way it reads palette labels) and shows that, e.g. "User 1: Scott M |
  LogicProductions". What Eos sends for users is written to the Log.

## 2.22.1 - 2026-12-21

### Changed
- Akai Fire keypad: the number pad is back on the left by default. Right is still
  one click away in Mapping options.

## 2.22.0 - 2026-12-21

### Added
- Akai Fire keypad: the number pad block (the layout's first 6 columns: digits,
  + - Thru Enter, @ Full Out Level, +% -% Home Sneak) sits on the right by default.
  Switch it to the left under Mapping options, or with `[keypad] side` in the
  mapping. The other keys move across beside it. The Launchpad keeps its layout.

## 2.21.1 - 2026-12-21

### Fixed
- The show name no longer includes the date and time Eos adds to saved show files
  ("Winter Gala 2026-12-21 04-30-12 AM" shows as "Winter Gala").

## 2.21.0 - 2026-12-21

### Added
- Programming keypad mode for the Launchpad and Akai Fire: the grid becomes a number
  pad (7 8 9 / 4 5 6 / 1 2 3 / Clear 0 .) with colour-coded keys for + - Thru Enter,
  @ Full Out Level, +% -% Home Sneak, Chan Group Cue Sub, palettes and presets,
  Record Update Delete Copy To, Label Time Go To Cue Undo, Live Blind Last Next,
  Highlight Rem Dim Select Last.
  - Fire: the BANK (mode) button toggles it. The Channel / Mixer / User 1 / User 2
    lights now show the grid's mode: faders, keypad, palettes, fader pages.
  - Launchpad: press top 5 and top 6 together (`[keypad] chord` in the mapping).
  - Keys are ordinary bindings with `when = "keypad"`, editable in the app.
  - The Pads card labels the keys and shows the command line; the Fire's screen
    shows the command line while the keypad is on.
- The bridge reads the OSC user's command line from Eos.

### Changed
- Fire BANK no longer does Select Last (it's on the keypad).
- Users show as Eos names them, e.g. "User 1: Scott M | LogicProductions". The list
  Eos sends is written to the Log so it can be checked.
- The user pill scrolls when its text is too long. Narrow windows shorten the
  surface, selection and lock pills so everything fits.

### Fixed
- Switching the Eos user while running now also reads the new user's selection
  (it kept reading the old one).

## 2.20.0 - 2026-12-21

### Added
- A user pill in the top bar ("User 1 · FOH"). Click it to switch to another user Eos
  lists for the show.

### Changed
- Akai Fire locked screen: the show name is one line of big text that scrolls when
  it's too long to fit, instead of wrapping.
- The Fire's screen is sent again every 2 s even when nothing changed, so it doesn't
  time out and go dark.

## 2.19.0 - 2026-12-21

### Added
- Setup: the Eos user is a dropdown of the users Eos lists for the show
  (`/eos/get/userlist`), e.g. "User 2 · ETCnomad (Prog-Laptop)". Picking one switches
  the bridge to that user straight away, no restart. The number box next to it still
  takes any user number.

## 2.18.0 - 2026-12-21

### Added
- The bridge reads the open show's name from Eos (`/eos/get/show/path`, and the
  `/eos/out/event/show/...` events sent when a show is saved, loaded or cleared).
- Akai Fire screen while locked: "LOCKED | Show Name", with a padlock beside the
  show's name (wrapped over up to 3 lines). Without a show name it shows the big
  padlock as before.

## 2.17.0 - 2026-12-21

### Added
- Akai Fire default mapping uses the spare buttons as console keys: REC = Record,
  PATTERN = Update, BROWSER = Clear, BANK = Select Last, pushing the Select knob =
  Enter, solo 1-4 = Highlight, Rem Dim, Home, Sneak. SHIFT and ALT stay free for the
  lock sequence.

## 2.16.1 - 2026-12-21

### Changed
- Akai Fire default mapping: the bumps moved from the bottom row to the grey pads
  (columns 11-15: top row bumps 1-5, second row bumps 6-10), so the virtual faders
  use all 4 rows (0% / 50% / 75% / 100%). The macros left there are now 1-14.

## 2.16.0 - 2026-12-21

### Added
- Akai Fire screen (not yet tested on hardware). The OLED shows:
  - a header with the fader page, and the selection count, NO EOS or LOCKED;
  - the active cue big, its label, the next cue and a fade progress bar;
  - the pad mode (e.g. colour palettes) while one is on;
  - a knob's parameter and value while you touch it, for 1.5 s after you let go;
  - a padlock while the surface is locked.
  It redraws only when the picture changes. The Live view's Pads card shows the same
  picture, and `--demo akai-fire` animates it.



### Added
- Akai Fire support (not yet tested on hardware). Default mapping:
  - Pads, columns 1-10: virtual faders 1-10 on rows 2-4 (0% / 67% / 100%), lit to the
    Eos level over RGB SysEx; bottom row: bumps 1-10; columns 11-16: macros 1-24.
  - Knobs Volume / Pan / Filter / Resonance: intensity, pan, tilt, zoom of the
    selection. Select knob: fader page.
  - PLAY = GO, STOP = STOP/BACK, pattern and grid arrows = fader page.
  - STEP / NOTE / DRUM: colour / focus / beam palettes; hold PERFORM: fader pages.
  - Lock: Shift, Alt, Shift, Alt. The padlock is drawn on the 4 x 16 grid.
  - Button LEDs glow dull, bright while pressed or active.
- Relative knobs can drive faders (1% per click), fader pages and encoder wheels.
- Pad modes, the lock and the Pads card work on any pad grid size.
- `--demo akai-fire`.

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
