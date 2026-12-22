#!/usr/bin/env bash
# Started by the app's Updates page, in its own systemd unit: take the new commits and
# run the installer. The result is left for the page to read.
set -u
# All of it is read before it runs, because the merge may change this file.
main() {
  cd "$(dirname "$0")/.." || exit 1
  local out="$HOME/.local/share/sarissio"
  mkdir -p "$out"
  if { git merge --ff-only '@{u}' && ./install.sh; } >"$out/update.log" 2>&1; then
    echo ok >"$out/update.state"
  else
    echo failed >"$out/update.state"
  fi
}
main
