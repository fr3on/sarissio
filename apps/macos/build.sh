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

# The window shown on opening it: drag the app onto Applications.
mkdir "$work/image"
cp -R "$app" "$work/image/"
ln -s /Applications "$work/image/Applications"
hdiutil create -quiet -volname "Sarissio Sync" -srcfolder "$work/image" -format UDZO "$out/SarissioSync.dmg"
if [ -n "${SIGN:-}" ]; then
    codesign --force --timestamp --sign "$SIGN" "$out/SarissioSync.dmg"
fi
if [ -n "${NOTARY:-}" ]; then
    xcrun notarytool submit "$out/SarissioSync.dmg" --keychain-profile "$NOTARY" --wait
    xcrun stapler staple "$out/SarissioSync.dmg"
fi
echo "Built $out/SarissioSync.dmg"
