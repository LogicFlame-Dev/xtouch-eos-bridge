#!/usr/bin/env bash
# Wraps a (universal) eos-bridge binary into "Eos Bridge.app" and a .dmg with
# an Applications shortcut to drag it onto. Runs on macOS.
#   installer/macos/make-dmg.sh <binary> <version> <out dir>
set -euo pipefail
bin=$1 version=$2 out=$3
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=$(mktemp -d)
app="$work/Eos Bridge.app"

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/eos-bridge"
chmod +x "$app/Contents/MacOS/eos-bridge"
sed "s/__VERSION__/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"

# Icon: every size macOS wants, from the 1024 px logo.
set_dir="$work/AppIcon.iconset"
mkdir -p "$set_dir"
for s in 16 32 128 256 512; do
  sips -z $s $s "$root/assets/icon-1024.png" --out "$set_dir/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d "$root/assets/icon-1024.png" --out "$set_dir/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$app/Contents/Resources/AppIcon.icns"

# Not signed with a developer certificate: an ad-hoc signature is still
# needed for Apple Silicon to run it.
codesign --force --deep --sign - "$app"

stage="$work/dmg"
mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
cp "$root/ci/TEST-BUILD.txt" "$stage/READ ME FIRST.txt"
mkdir -p "$out"
hdiutil create -volname "Eos Bridge" -srcfolder "$stage" -ov -format UDZO \
  "$out/EosBridge-$version-macos.dmg"
echo "$out/EosBridge-$version-macos.dmg"
