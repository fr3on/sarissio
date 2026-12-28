#!/usr/bin/env bash
# Put a release together from programs already built.
# usage: deploy/package.sh VERSION BIN_DIR OUT_DIR
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
version=$1 bins=$2 out=$3
arch=$(uname -m) # of the machine the programs were built on
name=sarissio-linux-$arch
# x86_64 keeps the plain name, which installed servers already ask for.
sums=SHA256SUMS
[ "$arch" = x86_64 ] || sums=SHA256SUMS-$arch
stage=$(mktemp -d)
trap 'rm -rf "${stage:?}"' EXIT
mkdir -p "$stage/$name/bin" "$stage/$name/deploy" "$out"
for p in sarissio sarissio-gateway sarissio-control; do
  cp "$bins/$p" "$stage/$name/bin/$p"
  chmod 755 "$stage/$name/bin/$p"
done
cp "$repo/install.sh" "$repo/LICENSE" "$stage/$name/"
cp "$repo"/deploy/*.service "$repo/deploy/update-release.sh" "$repo/deploy/radiance-update.sh" "$repo/deploy/sarissio-engine.example.yaml" "$stage/$name/deploy/"
echo "$version" >"$stage/$name/VERSION"
echo "$arch" >"$stage/$name/ARCH"
tar -czf "$out/$name.tar.gz" -C "$stage" "$name"
(cd "$out" && sha256sum "$name.tar.gz" >"$sums")
