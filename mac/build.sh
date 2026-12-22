#!/bin/sh
# Build Sarissio.app and dist/Sarissio.dmg, signed with your Developer ID (Apple silicon).
#
#   mac/build.sh                              sign
#   NOTARY_PROFILE=name mac/build.sh          sign, have Apple notarize, staple
#
# IDENTITY picks the certificate if there is more than one. A notary profile is made once:
#   xcrun notarytool store-credentials name --apple-id you@example.com --team-id TEAMID
set -eu
cd "$(dirname "$0")/.."

identity=${IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -1)}
[ -n "$identity" ] || { echo "no Developer ID Application certificate found" >&2; exit 1; }
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
out=dist/mac
app=$out/Sarissio.app

(cd web && npm run build)
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release --quiet

rm -rf "${out:?}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"
sed "s/>VERSION</>$version</g" mac/Info.plist >"$app/Contents/Info.plist"
cp mac/AppIcon.icns "$app/Contents/Resources/"
cp target/release/sarissio "$app/Contents/Helpers/sarissio"
swiftc -O -target arm64-apple-macos13.0 mac/Sarissio.swift -o "$app/Contents/MacOS/Sarissio"

sign() { codesign --force --options runtime --timestamp --sign "$identity" "$@"; }
sign --identifier com.sarissio.app.helper "$app/Contents/Helpers/sarissio"
sign "$app"
codesign --verify --deep --strict "$app"

mkdir "$out/disk"
cp -R "$app" "$out/disk/"
ln -s /Applications "$out/disk/Applications"
hdiutil create -quiet -ov -volname Sarissio -srcfolder "$out/disk" -format UDZO dist/Sarissio.dmg
sign dist/Sarissio.dmg

if [ -n "${NOTARY_PROFILE:-}" ]; then
  xcrun notarytool submit dist/Sarissio.dmg --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple dist/Sarissio.dmg
  spctl --assess --type open --context context:primary-signature --verbose dist/Sarissio.dmg
else
  echo "Signed, not notarized: macOS will warn people who download it."
fi
echo "dist/Sarissio.dmg"
