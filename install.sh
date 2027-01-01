#!/usr/bin/env bash
# Install or update Sarissio on this Linux machine, as your own user (no sudo).
# From a release archive the programs are ready; from the source they are built here.
# Safe to repeat. If the new version does not answer, the previous one is put back.
#
# usage: ./install.sh [--engine-dir DIR] [--restart-engine]
#   --engine-dir DIR   the folder with radiance/ and the models, if not found by itself
#   --restart-engine   also restart Radiance, after changing its settings
set -euo pipefail
cd "$(dirname "$0")"

say() { echo "==> $*"; }
die() { echo "install: $*" >&2; exit 1; }

engine_dir="" restart_engine=0
while [ $# -gt 0 ]; do
  case $1 in
    --engine-dir) [ $# -gt 1 ] || die "--engine-dir needs a folder"; engine_dir=$2; shift 2 ;;
    --restart-engine) restart_engine=1; shift ;;
    -h | --help) sed -n '2,8s/^# \{0,1\}//p' install.sh; exit 0 ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
done

: "${HOME:?}"
bin="$HOME/.local/bin"
data="$HOME/.local/share/sarissio"
conf="$HOME/.config/sarissio"
units="$HOME/.config/systemd/user"
link="$data/engine"
programs="sarissio sarissio-gateway sarissio-control"
services="sarissio-engine sarissio-gateway sarissio-web"
# The Radiance this version is meant for. An older build still installs, with a note.
radiance_wanted=2.14.0
export PATH="$HOME/.cargo/bin:$PATH"

say "Checking this machine"
[ "$(uname -s)" = Linux ] || die "the server needs Linux"
# A release archive holds the programs; the source tree does not.
prebuilt=0
if [ -x bin/sarissio ]; then prebuilt=1; fi
tools="curl systemctl"
if [ "$prebuilt" = 1 ]; then
  built=$(cat ARCH 2>/dev/null || echo x86_64)
  [ "$(uname -m)" = "$built" ] || die "this release is for $built; download the one for $(uname -m)"
else
  tools="cargo $tools"
fi
for tool in $tools; do
  command -v "$tool" >/dev/null || die "$tool is not installed"
done
systemctl --user show-environment >/dev/null 2>&1 || die "no systemd user session here"

# radiance is 0 where this script does not run the engine: SGLang is in use, or this is an
# NVIDIA machine with no Radiance, where the engine is installed from the app.
radiance=1
if [ -f "$conf/sglang.json" ]; then radiance=0
elif [ -z "$engine_dir" ]; then
  if [ -e "$link" ]; then engine_dir=$(readlink -f "$link")
  else
    for dir in "$HOME/sarissio" "$HOME/engine_trials" "$HOME"; do
      if [ -x "$dir/radiance/build/bin/radiance" ]; then engine_dir=$dir; break; fi
    done
    if [ -z "$engine_dir" ]; then
      command -v nvidia-smi >/dev/null || die "no Radiance build found; say where it is: ./install.sh --engine-dir DIR"
      radiance=0
    fi
  fi
fi
if [ "$radiance" = 1 ]; then
  [ -x "$engine_dir/radiance/build/bin/radiance" ] ||
    die "no Radiance build in $engine_dir/radiance (https://codeberg.org/StillDeadcode/radiance)"
  engine_dir=$(cd "$engine_dir" && pwd -P)
  [ -f "$conf/sarissio-engine.yaml" ] ||
    die "write $conf/sarissio-engine.yaml first (start from deploy/sarissio-engine.example.yaml)"
else
  # The engine's service, if any, is the app's: it is left alone.
  services="sarissio-gateway sarissio-web"
fi

if [ "$prebuilt" = 1 ]; then
  built=bin
else
  # The page is built into the program, so it is built first.
  if [ ! -f web/dist/index.html ] || [ -n "$(find web/src web/index.html web/package.json -newer web/dist/index.html 2>/dev/null)" ]; then
    command -v npm >/dev/null || die "web/dist is missing or old, and npm is not installed"
    say "Building the web page"
    (cd web && npm ci --ignore-scripts --no-audit --no-fund && npm run build)
  fi

  say "Testing and building (needs the SQLite and OpenSSL development packages)"
  cargo test --locked --quiet >/dev/null || die "tests failed; nothing was installed (run: cargo test)"
  cargo build --locked --release --quiet
  built=${CARGO_TARGET_DIR:-target}/release
fi

mkdir -p "$bin" "$conf" "$units" "$data/downloads"

ip=$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' || true)
ip=${ip:-127.0.0.1}
gateway_env="$conf/sarissio-gateway.env"
web_env="$conf/sarissio-web.env"
[ -f "$gateway_env" ] || echo "LISTEN=$ip:25601" >"$gateway_env"
grep -q '^CONTEXT=' "$gateway_env" || echo CONTEXT=262144 >>"$gateway_env"
grep -q '^THRESHOLD=' "$gateway_env" || echo THRESHOLD=0.6 >>"$gateway_env"
[ -f "$web_env" ] || printf 'SARISSIO_LISTEN=%s:25600\nSARISSIO_NAME=%s:25600\n' "$ip" "$(uname -n | cut -d. -f1).local" >"$web_env"
# Read, not run: the files are for systemd, where a value may hold spaces.
gateway_at=$(sed -n 's/^LISTEN=//p' "$gateway_env")
web_at=$(sed -n 's/^SARISSIO_LISTEN=//p' "$web_env")

running=$(curl -s -m 3 http://127.0.0.1:25603/metrics | awk '/^(vllm:num_requests_running|sglang:num_running_reqs)/ {n += $2} END {print int(n)}' || true)
[ "${running:-0}" = 0 ] || die "the model is answering $running request(s); try again after"

# The services had these names before.
old=""
for name in agent-radiance agent-proxy; do
  if [ -f "$units/$name.service" ]; then old="$old $name"; fi
done
old_boot=""
for name in $old; do
  if systemctl --user is-enabled --quiet "$name"; then old_boot="$old_boot $name"; fi
done
first=0
[ -f "$units/sarissio-gateway.service" ] || first=1

# Keep what is there now, to put back if the new version does not answer.
keep=$(mktemp -d)
for p in $programs; do
  if [ -f "$bin/$p" ]; then cp -p "$bin/$p" "$keep/$p"; fi
done
for s in $services; do
  if [ -f "$units/$s.service" ]; then cp -p "$units/$s.service" "$keep/$s.service"; fi
done
old_link=$(readlink "$link" 2>/dev/null || true)

done_ok=0
put_back() {
  if [ "$done_ok" = 1 ]; then rm -rf "${keep:?}"; return; fi
  trap - EXIT
  set +e
  echo "install: failed; putting the previous version back" >&2
  if [ -n "$old" ]; then systemctl --user stop $services 2>/dev/null; fi
  for p in $programs; do
    if [ -f "$keep/$p" ]; then cp -p "$keep/$p" "$bin/$p.new" && mv "$bin/$p.new" "$bin/$p"
    else rm -f "${bin:?}/${p:?}"; fi
  done
  for s in $services; do
    if [ -f "$keep/$s.service" ]; then cp -p "$keep/$s.service" "$units/$s.service"
    else systemctl --user disable --quiet "$s" 2>/dev/null; rm -f "${units:?}/${s:?}.service"; fi
  done
  if [ -n "$old_link" ]; then ln -sfn "$old_link" "$link"; fi
  for name in $old; do
    if [ -f "$units/$name.service.replaced" ]; then mv "$units/$name.service.replaced" "$units/$name.service"; fi
  done
  systemctl --user daemon-reload
  for name in $old_boot; do systemctl --user enable --quiet "$name"; done
  for name in $old; do systemctl --user start "$name"; done
  for s in $services; do
    # Radiance is only started: restarting it would load the model again for nothing.
    verb=restart
    if [ "$s" = sarissio-engine ] && [ "$restart_engine" = 0 ]; then verb=start; fi
    if [ -f "$keep/$s.service" ]; then systemctl --user "$verb" "$s"; fi
  done
  rm -rf "${keep:?}"
}
trap put_back EXIT

say "Installing programs into $bin"
for p in $programs; do
  cp "$built/$p" "$bin/$p.new"
  chmod 755 "$bin/$p.new"
  mv "$bin/$p.new" "$bin/$p"
done
if [ -f dist/SarissioSync.dmg ]; then cp dist/SarissioSync.dmg "$data/downloads/"; fi
cp deploy/update-release.sh "$data/update-release.sh.new"
mv "$data/update-release.sh.new" "$data/update-release.sh"
cp deploy/radiance-update.sh "$data/radiance-update.sh.new"
mv "$data/radiance-update.sh.new" "$data/radiance-update.sh"
if [ "$radiance" = 1 ]; then ln -sfn "$engine_dir" "$link"; fi

say "Installing services"
for name in $old; do
  systemctl --user disable --quiet "$name" 2>/dev/null || true
  systemctl --user stop "$name"
  mv "$units/$name.service" "$units/$name.service.replaced"
done
for s in $services; do cp "deploy/$s.service" "$units/$s.service"; done
systemctl --user daemon-reload
# On later runs, whether a service starts at boot stays as you set it in the app.
if [ -n "$old" ]; then
  if [ -n "$old_boot" ]; then systemctl --user enable --quiet sarissio-engine sarissio-gateway; fi
  systemctl --user enable --quiet sarissio-web
elif [ "$first" = 1 ]; then
  systemctl --user enable --quiet $services
fi

if [ "$radiance" = 1 ]; then
  say "Starting Radiance (loading a model takes a few minutes)"
  if [ "$restart_engine" = 1 ]; then systemctl --user stop sarissio-engine; fi
  systemctl --user start sarissio-engine
  up=0
  for _ in $(seq "${WAIT_TRIES:-450}"); do
    if curl -s -m 2 http://127.0.0.1:25603/metrics | grep '^radiance:' >/dev/null; then up=1; break; fi
    sleep 2
  done
  [ "$up" = 1 ] || die "Radiance did not come up; see: journalctl --user -u sarissio-engine"
fi

say "Starting the gateway and the web app"
answers() {
  for _ in $(seq 10); do
    if curl -s -f -m 3 -o /dev/null "$1"; then return 0; fi
    sleep 1
  done
  return 1
}
systemctl --user restart sarissio-gateway
# Without a model behind it the gateway has no health to report, only itself running.
if [ "$radiance" = 1 ]; then answers "http://$gateway_at/health"
else sleep 2 && systemctl --user is-active --quiet sarissio-gateway; fi || die "the gateway did not answer; see: journalctl --user -u sarissio-gateway"
systemctl --user restart sarissio-web
answers "http://$web_at/" || die "the web app did not answer; see: journalctl --user -u sarissio-web"
done_ok=1

# For the Updates page: what was installed, and the checkout to take updates from.
if [ -d .git ]; then
  git rev-parse HEAD >"$data/version"
  pwd -P >"$data/checkout"
else
  if [ -f VERSION ]; then cp VERSION "$data/version"; else echo unknown >"$data/version"; fi
  rm -f "${data:?}/checkout"
fi

echo
echo "Web app:  http://$web_at/"
echo "Models:   http://$gateway_at/v1"
if [ "$radiance" = 0 ] && [ ! -f "$conf/sglang.json" ]; then echo "No engine yet: install SGLang on the app's Engine page."; fi
if [ "$radiance" = 1 ]; then
  # The engine in use is the one the app last switched to, or else the one beside the models.
  running=$(cat "$data/radiance-active" 2>/dev/null || echo "$engine_dir/radiance")
  have=$(sed -n 's/^CMAKE_PROJECT_VERSION:[A-Z]*=//p' "$running/build/CMakeCache.txt" 2>/dev/null || true)
  if [ -n "$have" ] && [ "$(printf '%s\n' "$have" "$radiance_wanted" | sort -V | head -n 1)" != "$radiance_wanted" ]; then
    echo "Radiance $have is older than $radiance_wanted, which this version is meant for. Build $radiance_wanted, or update on the app's Updates page."
  fi
fi
if [ -n "$old" ]; then echo "Replaced the old services:$old. Their unit files are kept as *.replaced in $units."; fi
if [ "$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null || true)" = no ]; then
  echo "To start at boot without signing in: loginctl enable-linger $(id -un)"
fi
