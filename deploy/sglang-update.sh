#!/usr/bin/env bash
# Started by the app's Updates page, in its own systemd unit: install a released SGLang in a
# folder of its own, beside the one in use, and switch to it. The helper switches back if the
# model does not answer. What was in use is never touched.
# usage: sglang-update.sh vX.Y.Z
set -u

data="$HOME/.local/share/sarissio"
tag=${1:-}
[[ $tag =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]] || exit 2
version=${BASH_REMATCH[1]}
venv="$data/sglang/$version"

say() { echo "==> $*"; }

install() {
  say "Making a new environment for SGLang $version"
  python3 -m venv "$venv" || return 1
  say "Downloading SGLang $version and what it needs, several GB"
  "$venv/bin/pip" install --progress-bar off "sglang==$version" || return 1
  say "Switching the model server over, and asking it a question"
  local said
  for _ in $(seq 60); do
    said=$(echo "{\"do\":\"engine-switch\",\"version\":\"$version\"}" | "$HOME/.local/bin/sarissio-control" update)
    echo "$said"
    case $said in
      *'"busy"'*) say "The model is answering a request; trying again shortly"; sleep 10 ;;
      *'"restarted_engine"'*) return 0 ;;
      *) return 1 ;;
    esac
  done
  return 1
}

if install >>"$data/update.log" 2>&1; then
  echo ok >"$data/update.state"
  say "SGLang $version is in use" >>"$data/update.log"
else
  echo failed >"$data/update.state"
  say "SGLang was not changed" >>"$data/update.log"
fi
