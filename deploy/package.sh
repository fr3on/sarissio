#!/usr/bin/env bash
# Put a release together from programs already built.
# usage: deploy/package.sh VERSION BIN_DIR OUT_DIR [MAC_SYNC_PROGRAM]
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
version=$1 bins=$2 out=$3 mac=${4:-}
name=sarissio-linux-x86_64
stage=$(mktemp -d)
trap 'rm -rf "${stage:?}"' EXIT
mkdir -p "$stage/$name/bin" "$stage/$name/deploy" "$out"
for p in sarissio sarissio-gateway sarissio-control; do
  cp "$bins/$p" "$stage/$name/bin/$p"
  chmod 755 "$stage/$name/bin/$p"
done
cp "$repo/install.sh" "$repo/LICENSE" "$stage/$name/"
cp "$repo"/deploy/*.service "$repo/deploy/update-release.sh" "$repo/deploy/sarissio-engine.example.yaml" "$stage/$name/deploy/"
echo "$version" >"$stage/$name/VERSION"
if [ -n "$mac" ]; then
  mkdir -p "$stage/$name/dist"
  cp "$mac" "$stage/$name/dist/sarissio-macos-arm64"
  chmod 755 "$stage/$name/dist/sarissio-macos-arm64"
fi
tar -czf "$out/$name.tar.gz" -C "$stage" "$name"
(cd "$out" && sha256sum "$name.tar.gz" >SHA256SUMS)
