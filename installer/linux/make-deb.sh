#!/usr/bin/env bash
# Builds a .deb (Debian, Ubuntu, Mint, Pop!_OS...) from a release binary.
#   installer/linux/make-deb.sh <binary> <version> <out dir>
set -euo pipefail
bin=$1 version=$2 out=$3
root=$(cd "$(dirname "$0")/../.." && pwd)
pkg=$(mktemp -d)/eos-bridge_${version}_amd64

install -Dm755 "$bin" "$pkg/usr/bin/eos-bridge"
install -Dm644 "$root/assets/eos-bridge.desktop" "$pkg/usr/share/applications/eos-bridge.desktop"
for s in 256 512; do
  install -Dm644 "$root/assets/icon-$s.png" "$pkg/usr/share/icons/hicolor/${s}x${s}/apps/eos-bridge.png"
done
install -Dm644 "$root/LICENSE" "$pkg/usr/share/doc/eos-bridge/copyright"

mkdir -p "$pkg/DEBIAN"
size=$(du -sk "$pkg/usr" | cut -f1)
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: eos-bridge
Version: $version
Section: sound
Priority: optional
Architecture: amd64
Depends: libc6, libasound2 | libasound2t64, libgtk-3-0 | libgtk-3-0t64, libayatana-appindicator3-1, libxdo3
Installed-Size: $size
Maintainer: LogicFlame Development <noreply@logicflame.dev>
Homepage: https://github.com/LogicFlame-Dev/eos-bridge
Description: Connect MIDI control surfaces to ETC Eos
 Eos Bridge drives ETC Eos consoles over OSC from MIDI control surfaces:
 Behringer X-Touch Compact, Novation Launchpad and Akai Fire.
CONTROL

mkdir -p "$out"
dpkg-deb --root-owner-group --build "$pkg" "$out/eos-bridge_${version}_amd64.deb"
echo "$out/eos-bridge_${version}_amd64.deb"
