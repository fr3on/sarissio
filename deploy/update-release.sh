#!/usr/bin/env bash
# Started by the app's Updates page, in its own systemd unit: download a release, check
# it, and run its installer. The result is left for the page to read.
# usage: update-release.sh vX.Y.Z
set -u
name=sarissio-linux-x86_64

install_release() { # tag, work folder
  local base=https://github.com/fr3on/sarissio/releases/download/$1 file
  cd "$2" || return 1
  for file in "$name.tar.gz" SHA256SUMS; do
    echo "==> Downloading $file from $1"
    curl -fsSL -m 600 -o "$file" "$base/$file" || return 1
  done
  sha256sum -c SHA256SUMS && tar -xzf "$name.tar.gz" || return 1
  # The Mac sync program, for the web app to hand out. It is built later than the rest,
  # so a release may not have it yet; the server's update does not wait for it.
  local mac=sarissio-macos-arm64
  if curl -fsSL -m 600 -o "$mac" "$base/$mac" && curl -fsSL -m 60 -o "$mac.sha256" "$base/$mac.sha256" &&
    sha256sum -c "$mac.sha256"; then
    mkdir -p "$name/dist" && cp "$mac" "$name/dist/$mac"
  else
    echo "==> No Mac sync program in $1 yet; keeping what is here"
  fi
  "./$name/install.sh"
}

# All of it is read before it runs, because the installer replaces this file.
main() {
  local tag=${1:-} out="$HOME/.local/share/sarissio" work
  [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
  mkdir -p "$out"
  work=$(mktemp -d) || exit 1
  if (install_release "$tag" "$work") >"$out/update.log" 2>&1; then
    echo ok >"$out/update.state"
  else
    echo failed >"$out/update.state"
  fi
  rm -rf "${work:?}"
}
main "$@"
