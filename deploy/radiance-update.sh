#!/usr/bin/env bash
# Started by the app's Updates page, in its own systemd unit: build a tagged Radiance
# release beside the one in use, switch to it, and switch back if it does not answer.
# Builds that were in use are never touched. The result is left for the page to read.
# usage: radiance-update.sh vX.Y.Z
set -u

data="$HOME/.local/share/sarissio"
yaml="$HOME/.config/sarissio/sarissio-engine.yaml"
drop="$HOME/.config/systemd/user/sarissio-engine.service.d"
engine=http://127.0.0.1:25603

say() { echo "==> $*"; }

running() {
  curl -s -m 3 "$engine/metrics" | awk '/^vllm:num_requests_running/ {n += $2} END {print int(n)}'
}

# The cards a build has kernels for, as its own settings record them.
built_for() {
  sed -n 's/^RAD_GPU_TARGETS:[A-Z]*=//p' "$1/build/CMakeCache.txt" 2>/dev/null
}

# The cards to build for: those of the build in use, else those ROCm lists here. Radiance does
# not always find ROCm's tool itself, and then makes an engine that runs on the processor alone.
targets() {
  local found tool
  found=$(built_for "$1")
  if [ -z "$found" ]; then
    tool=$(command -v amdgpu-arch || echo /usr/lib64/rocm/llvm/bin/amdgpu-arch)
    found=$("$tool" 2>/dev/null | grep '^gfx' | sort -u | paste -sd ';' -)
  fi
  echo "$found"
}

# The engine is up and answers a real question.
answers() {
  local body='{"model":"qwen4","max_tokens":32,"messages":[{"role":"user","content":"Say ready."}]}' _ restarts
  for _ in $(seq "${WAIT_TRIES:-200}"); do
    if curl -s -m 2 "$engine/metrics" | grep '^radiance:' >/dev/null; then
      curl -s -f -m 180 -H 'Content-Type: application/json' -d "$body" "$engine/v1/chat/completions" |
        grep '"choices"' >/dev/null
      return
    fi
    if [ "$(systemctl --user is-active sarissio-engine)" = failed ]; then return 1; fi
    # An engine that keeps crashing is restarted again and again and never counts as failed.
    restarts=$(systemctl --user show sarissio-engine -p NRestarts --value 2>/dev/null)
    [ "${restarts:-0}" -lt 8 ] || return 1
    sleep 3
  done
  return 1
}

restart() {
  systemctl --user daemon-reload &&
    systemctl --user reset-failed sarissio-engine 2>/dev/null
  systemctl --user restart sarissio-engine
}

# Point the settings at a build's own kernel folder, also in the copy a rollback uses.
use_home() {
  local file
  for file in "$yaml" "$yaml.previous"; do
    [ -f "$file" ] || continue
    sed -i "s|^\([[:space:]]*radiance-home:\).*|\1 $1/build/radiance_home|" "$file"
  done
}

# Start from a copy of the checkout in use, so only what the release adds is downloaded.
# The server it comes from can be briefly unwell, so it is asked a few times.
fetch() { # current, origin, tag, new
  local try
  git clone --quiet --no-checkout "$1" "$4" && git -C "$4" remote set-url origin "$2" || return 1
  for try in 1 2 3 4 5; do
    if git -C "$4" fetch --quiet origin tag "$3" --no-tags &&
      git -C "$4" -c advice.detachedHead=false checkout --quiet "$3"; then return 0; fi
    echo "The download failed (try $try of 5)"
    [ "$try" = 5 ] || sleep $((try * 20))
  done
  return 1
}

update() {
  local tag=$1 current new origin keep cards
  local gpu=()
  current=$(cat "$data/radiance-active" 2>/dev/null || readlink -f "$data/engine/radiance")
  new="$data/radiance-builds/$tag"
  [ "$current" != "$new" ] || { echo "$tag is already in use"; return 1; }
  origin=$(git -C "$current" remote get-url origin) || return 1

  cards=$(targets "$current")
  [ -z "$cards" ] || gpu=(-DRAD_WITH_HIP=ON "-DRAD_GPU_TARGETS=$cards")

  # A build left from before without these cards' kernels is made again.
  if [ ! -f "$new/.built" ] || [ "$(built_for "$new")" != "$cards" ]; then
    say "Downloading $tag from $origin"
    rm -rf "${new:?}"
    fetch "$current" "$origin" "$tag" "$new" || return 1
    say "Building $tag; the engine keeps running meanwhile"
    local began=$SECONDS
    # Without Radiance's own tests, which take a large part of the build. The switch below
    # asks the new engine a real question and goes back if it does not answer.
    cmake -S "$new" -B "$new/build" -G Ninja -DRAD_BUILD_TESTS=OFF ${gpu[@]+"${gpu[@]}"} &&
      cmake --build "$new/build" -j"$(nproc)" || return 1
    [ -x "$new/build/bin/radiance" ] || { echo "the build left no radiance program"; return 1; }
    touch "$new/.built"
    # For the Updates page: how long a build takes on this machine.
    echo $((SECONDS - began)) >"$data/radiance-build.seconds"
  fi

  say "Waiting for requests to finish"
  for _ in $(seq 120); do
    [ "$(running)" = 0 ] && break
    sleep 5
  done
  [ "$(running)" = 0 ] || { echo "the model stayed busy; $tag is built, update again to switch"; return 1; }

  # Held so that a settings change does not restart the engine in the middle.
  exec 9>"$HOME/.config/sarissio/apply.lock"
  flock -w 600 9 || return 1

  keep=$(mktemp -d) || return 1
  cp -p "$yaml" "$keep/yaml"
  [ -f "$drop/radiance.conf" ] && cp -p "$drop/radiance.conf" "$keep/radiance.conf"

  say "Switching the engine to $tag (loading a model takes a few minutes)"
  mkdir -p "$drop"
  printf '[Service]\nExecStart=\nExecStart="%s/build/bin/radiance" --config %%h/.config/sarissio/sarissio-engine.yaml\n' \
    "$new" >"$drop/radiance.conf"
  use_home "$new"
  if restart && answers; then
    echo "$new" >"$data/radiance-active"
    rm -rf "${keep:?}"
    say "Radiance $tag is running; the previous build is kept in $current"
    return 0
  fi

  say "$tag did not answer; going back"
  use_home "$current"
  cp -p "$keep/yaml" "$yaml"
  if [ -f "$keep/radiance.conf" ]; then cp -p "$keep/radiance.conf" "$drop/radiance.conf"
  else rm -f "${drop:?}/radiance.conf"; fi
  rm -rf "${keep:?}"
  if restart && answers; then say "The previous build answers again"
  else say "The previous build did not answer either; see: journalctl --user -u sarissio-engine"; fi
  return 1
}

# All of it is read before it runs.
main() {
  local tag=${1:-}
  [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
  mkdir -p "$data/radiance-builds"
  if update "$tag" >"$data/update.log" 2>&1; then
    echo ok >"$data/update.state"
  else
    echo failed >"$data/update.state"
  fi
}
main "$@"
