#!/usr/bin/env bash
# Runs install.sh and deploy/update.sh on Linux against a throwaway HOME, with stand-ins
# for systemd and the network: nothing on the machine is touched.
# usage: tests/install.sh   (needs cargo, git, and web/dist already built)
set -u
repo=$(cd "$(dirname "$0")/.." && pwd)
[ -f "$repo/web/dist/index.html" ] || { echo "build web/dist first" >&2; exit 1; }
T=$(mktemp -d /tmp/sarissio_install.XXXXXX) || exit 1
trap 'rm -rf "${T:?}"' EXIT
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export CARGO_TARGET_DIR=$T/target LOG=$T/calls FAIL=$T/fail WAIT_TRIES=2
mkdir -p "$T/stub" "$T/src"
(cd "$repo" && tar --exclude=./target --exclude=./.git --exclude=./web/node_modules -cf - .) | tar -xf - -C "$T/src"
touch "$T/src/web/dist/index.html"

cat >"$T/stub/systemctl" <<'S'
#!/bin/sh
echo "$*" >>"$LOG"
S
cat >"$T/stub/curl" <<'S'
#!/bin/sh
for a; do
  # The unit tests fetch from a file, and need the real thing for it.
  case $a in file://*) exec /usr/bin/curl "$@" ;; esac
  u=$a
done
case $u in
  */metrics) echo 'radiance:x 1'; echo 'vllm:num_requests_running{m="q"} 0.0'
    if [ -n "${SGLANG_BUSY:-}" ]; then echo 'sglang:num_running_reqs{m="q"} 2.0'; fi ;;
  */health) [ ! -f "$FAIL" ] ;;
  */releases/download/*) cp "$RELEASE/${u##*/}" "$5" ;;
esac
S
printf '#!/bin/sh\necho no\n' >"$T/stub/loginctl"
chmod +x "$T"/stub/*
export PATH=$T/stub:$CARGO_HOME/bin:$PATH

failures=0
check() { # description, command...
  local what=$1; shift
  if "$@" >/dev/null 2>&1; then echo "  ok    $what"; else echo "  FAIL  $what"; failures=$((failures + 1)); sed 's/^/        /' "$T/out" | tail -15; fi
}
not() { ! "$@"; }
called() { grep -qxF -- "--user $*" "$LOG"; }
run() { : >"$LOG"; (cd "$1" && shift && ./install.sh "$@") >"$T/out" 2>&1; }
# A new HOME with Radiance and its settings, as a server has them.
server() {
  export HOME=$T/$1
  units=$HOME/.config/systemd/user conf=$HOME/.config/sarissio data=$HOME/.local/share/sarissio
  mkdir -p "$units" "$conf" "$HOME/engine_trials/radiance/build/bin"
  printf '#!/bin/sh\n' >"$HOME/engine_trials/radiance/build/bin/radiance"
  chmod +x "$HOME/engine_trials/radiance/build/bin/radiance"
  echo x >"$conf/sarissio-engine.yaml"
}

echo "fresh install"
server fresh
rm "$conf/sarissio-engine.yaml"
check "refuses without settings" not run "$T/src"
echo x >"$conf/sarissio-engine.yaml"
check "installs" run "$T/src"
check "three programs" test -x "$HOME/.local/bin/sarissio" -a -x "$HOME/.local/bin/sarissio-gateway" -a -x "$HOME/.local/bin/sarissio-control"
check "services start at boot" called enable --quiet sarissio-engine sarissio-gateway sarissio-web
check "no update source for a copy" test ! -e "$data/checkout"
check "updates" run "$T/src"
check "an update leaves boot as it is" not grep -q enable "$LOG"

echo "a busy SGLang"
check "waits for its requests" not env SGLANG_BUSY=1 bash -c "cd '$T/src' && ./install.sh >'$T/out' 2>&1"
check "says why" grep -q "answering 2" "$T/out"

echo "failed update"
echo marker >"$HOME/.local/bin/sarissio"
touch "$FAIL"
check "reports failure" not run "$T/src"
rm "${T:?}/fail"
check "previous program is back" grep -qx marker "$HOME/.local/bin/sarissio"

echo "an NVIDIA machine without Radiance"
server nvidia
rm -rf "${HOME:?}/engine_trials" "${conf:?}/sarissio-engine.yaml"
mkdir "$T/nvidia-stub"
printf '#!/bin/sh\n' >"$T/nvidia-stub/nvidia-smi"
chmod +x "$T/nvidia-stub/nvidia-smi"
check "installs" env PATH="$T/nvidia-stub:$PATH" bash -c ": >'$LOG'; '$T/src/install.sh' >'$T/out' 2>&1"
check "leaves the engine to the app" not grep -q sarissio-engine "$LOG"
check "no engine service" test ! -e "$units/sarissio-engine.service"
echo '{}' >"$conf/sglang.json"
echo theirs >"$units/sarissio-engine.service"
check "updates with SGLang in use" run "$T/src"
check "SGLang's service is kept" grep -qx theirs "$units/sarissio-engine.service"

echo "move from the old service names"
old() {
  server "$1"
  echo oldp >"$units/agent-proxy.service"
  echo oldr >"$units/agent-radiance.service"
  echo LISTEN=1.2.3.4:25601 >"$conf/sarissio-gateway.env"
}
old failed
touch "$FAIL"
check "reports failure" not run "$T/src"
rm "${T:?}/fail"
check "old units are back" grep -qx oldp "$units/agent-proxy.service"
check "old services started again" called start agent-proxy
check "new units are gone" test ! -e "$units/sarissio-gateway.service"
old moved
check "moves" run "$T/src"
check "old units kept aside" test -f "$units/agent-proxy.service.replaced" -a -f "$units/agent-radiance.service.replaced"
check "listen address kept" grep -qx LISTEN=1.2.3.4:25601 "$conf/sarissio-gateway.env"

echo "install from a release archive"
server release
"$T/src/deploy/package.sh" v9.9.9 "$CARGO_TARGET_DIR/release" "$T/out_release" >"$T/out" 2>&1
mkdir "$T/unpacked"
check "the archive matches its checksum" sh -c "cd '$T/out_release' && sha256sum -c SHA256SUMS*"
tar -xzf "$T/out_release/sarissio-linux-$(uname -m).tar.gz" -C "$T/unpacked"
check "installs without cargo" env PATH="$T/stub:/usr/bin:/bin" bash -c ": >'$LOG'; '$T/unpacked/sarissio-linux-$(uname -m)/install.sh' >'$T/out' 2>&1"
check "records the release" grep -qx v9.9.9 "$data/version"
check "keeps the updater" test -f "$data/update-release.sh"
check "follows releases" test ! -e "$data/checkout"
echo v0.0.1 >"$data/version"
RELEASE=$T/out_release "$data/update-release.sh" v9.9.9 >"$T/out" 2>&1
cp "$data/update.log" "$T/out"
check "update-release.sh succeeds" grep -qx ok "$data/update.state"
check "the release is installed" grep -qx v9.9.9 "$data/version"
check "without a Mac app yet" test ! -e "$data/downloads/SarissioSync.dmg"
echo mac >"$T/out_release/SarissioSync.dmg"
(cd "$T/out_release" && sha256sum SarissioSync.dmg >SarissioSync.dmg.sha256)
RELEASE=$T/out_release "$data/update-release.sh" v9.9.9 >"$T/out" 2>&1
check "takes the Mac app once it is there" grep -qx mac "$data/downloads/SarissioSync.dmg"
echo damaged >>"$T/out_release/sarissio-linux-$(uname -m).tar.gz"
echo v0.0.1 >"$data/version"
RELEASE=$T/out_release "$data/update-release.sh" v9.9.9 >"$T/out" 2>&1
check "a damaged download is refused" grep -qx failed "$data/update.state"
check "and nothing is installed" grep -qx v0.0.1 "$data/version"

echo "the Radiance version"
server version
cache=$HOME/engine_trials/radiance/build/CMakeCache.txt
echo "CMAKE_PROJECT_VERSION:STATIC=2.13.0" >"$cache"
check "installs an older one" run "$T/src"
check "and says it is older" grep -q "Radiance 2.13.0 is older than" "$T/out"
echo "CMAKE_PROJECT_VERSION:STATIC=2.14.0" >"$cache"
check "installs the one meant" run "$T/src"
check "and says nothing" not grep -q "is older than" "$T/out"
mkdir -p "$HOME/switched/build"
echo "CMAKE_PROJECT_VERSION:STATIC=2.9.0" >"$HOME/switched/build/CMakeCache.txt"
echo "$HOME/switched" >"$data/radiance-active"
check "installs after a switch in the app" run "$T/src"
check "and reads the build in use" grep -q "Radiance 2.9.0 is older than" "$T/out"

echo "update from the git checkout"
server git
g() { git -c user.name=t -c user.email=t@t -c commit.gpgsign=false -c init.defaultBranch=main "$@"; }
mkdir "$T/origin"
(cd "$T/src" && tar --exclude=./web/dist -cf - .) | tar -xf - -C "$T/origin"
g -C "$T/origin" init -q && g -C "$T/origin" add -A && g -C "$T/origin" commit -qm first
g clone -q "$T/origin" "$T/checkout"
cp -R "$T/src/web/dist" "$T/checkout/web/dist" && touch "$T/checkout/web/dist/index.html"
check "installs" run "$T/checkout"
check "records the version" grep -qx "$(git -C "$T/checkout" rev-parse HEAD)" "$data/version"
check "records the checkout" grep -qx "$(cd "$T/checkout" && pwd -P)" "$data/checkout"
g -C "$T/origin" commit -q --allow-empty -m second
git -C "$T/checkout" fetch -q
"$T/checkout/deploy/update.sh" >"$T/out" 2>&1
cp "$data/update.log" "$T/out"
check "update.sh succeeds" grep -qx ok "$data/update.state"
check "new version installed" grep -qx "$(git -C "$T/origin" rev-parse HEAD)" "$data/version"
g -C "$T/origin" commit -q --allow-empty -m third
git -C "$T/checkout" fetch -q
touch "$FAIL"
"$T/checkout/deploy/update.sh" >"$T/out" 2>&1
cp "$data/update.log" "$T/out"
check "update.sh reports a failure" grep -qx failed "$data/update.state"
rm "${T:?}/fail"

echo
[ "$failures" = 0 ] && echo "all passed" || echo "$failures failed"
exit "$((failures > 0))"
