#!/usr/bin/env bash
# Builds "Sarissio Sync.app" and a disk image of it into dist/.
#   SIGN="Developer ID Application: Name (TEAM)"  sign it (needed to run it on other Macs)
#   NOTARY=profile                                have Apple notarize the disk image too
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
out="$root/dist"
app="$out/Sarissio Sync.app"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Finder finds the disk by name: with another one open, the new one loses its background.
if [ -e "/Volumes/Sarissio Sync" ]; then
    echo 'Eject the "Sarissio Sync" disk in Finder first.' >&2
    exit 1
fi

(cd "$root/web" && npm run build >/dev/null)
(cd "$root" && cargo build --release -q)

rm -rf "$app" "$out/SarissioSync.dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources" "$work/AppIcon.iconset"
cp "$root/target/release/sarissio" "$app/Contents/Helpers/sarissio"
sed "s/VERSION/$version/g" "$here/Info.plist" >"$app/Contents/Info.plist"
swiftc -O -parse-as-library -target arm64-apple-macos14 -o "$app/Contents/MacOS/SarissioSync" \
    "$here/App.swift" "$here/Sync.swift" "$here/Views.swift" "$here/Mark.swift"
swiftc -parse-as-library -o "$work/icons" "$here/icon.swift" "$here/Mark.swift"
"$work/icons" "$work/AppIcon.iconset"
iconutil -c icns -o "$app/Contents/Resources/AppIcon.icns" "$work/AppIcon.iconset"

sign=(codesign --force --options runtime --sign "${SIGN:--}")
[ -n "${SIGN:-}" ] && sign+=(--timestamp)
"${sign[@]}" --identifier com.sarissio.sync "$app/Contents/Helpers/sarissio"
"${sign[@]}" "$app"
codesign --verify --strict --deep "$app"

# The window shown on opening it: drag the app onto Applications, over a drawn background.
mkdir -p "$work/image/.background"
cp -R "$app" "$work/image/"
ln -s /Applications "$work/image/Applications"
swiftc -parse-as-library -o "$work/background" "$here/background.swift"
"$work/background" "$work"
tiffutil -cathidpicheck "$work/bg.png" "$work/bg@2x.png" -out "$work/image/.background/bg.tiff" >/dev/null
# Finder keeps a window's look inside the image, so it is laid out on a writable copy first.
hdiutil create -quiet -volname "Sarissio Sync" -srcfolder "$work/image" -format UDRW "$work/rw.dmg"
volume="$(hdiutil attach -readwrite -noverify -noautoopen "$work/rw.dmg" | sed -n 's|.*\(/Volumes/.*\)$|\1|p')"
osascript - "$(basename "$volume")" <<'APPLESCRIPT' || echo "Finder could not arrange the window (allow it under Privacy & Security, Automation)." >&2
on run argv
  tell application "Finder"
    tell disk (item 1 of argv)
      open
      set current view of container window to icon view
      set toolbar visible of container window to false
      set statusbar visible of container window to false
      set the bounds of container window to {200, 140, 860, 568}
      set options to the icon view options of container window
      set arrangement of options to not arranged
      set icon size of options to 96
      set text size of options to 13
      set background picture of options to file ".background:bg.tiff"
      set position of item "Sarissio Sync.app" of container window to {180, 196}
      set position of item "Applications" of container window to {480, 196}
      update without registering applications
      delay 1
      close
    end tell
  end tell
end run
APPLESCRIPT
sync
grep -q backgroundImageAlias "$volume/.DS_Store" || { hdiutil detach -quiet "$volume"; echo "The window's background was not saved." >&2; exit 1; }
hdiutil detach -quiet "$volume"
hdiutil convert -quiet "$work/rw.dmg" -format UDZO -o "$out/SarissioSync.dmg"
if [ -n "${SIGN:-}" ]; then
    codesign --force --timestamp --sign "$SIGN" "$out/SarissioSync.dmg"
fi
if [ -n "${NOTARY:-}" ]; then
    xcrun notarytool submit "$out/SarissioSync.dmg" --keychain-profile "$NOTARY" --wait
    xcrun stapler staple "$out/SarissioSync.dmg"
fi
echo "Built $out/SarissioSync.dmg"
