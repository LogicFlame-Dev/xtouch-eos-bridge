#!/usr/bin/env sh
# Builds Eos Bridge and installs it for the current user, with its icon and a
# menu entry (needed for the taskbar/dock icon on GNOME, KDE and other desktops).
set -e
cd "$(dirname "$0")/.."
cargo build --release
install -Dm755 target/release/eos-bridge "$HOME/.local/bin/eos-bridge"
for size in 256 512; do
  install -Dm644 "assets/icon-$size.png" "$HOME/.local/share/icons/hicolor/${size}x${size}/apps/eos-bridge.png"
done
install -Dm644 assets/eos-bridge.desktop "$HOME/.local/share/applications/eos-bridge.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" || true
echo "Installed. Launch \"Eos Bridge\" from your app menu, or run: eos-bridge"
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Note: add ~/.local/bin to your PATH to run it from a terminal." ;; esac
