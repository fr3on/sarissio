#!/usr/bin/env bash
# Run on the server, from a copy of the repository: build, test, install and restart the
# gateway and the control helper. Safe to repeat.
#   deploy/gateway/deploy.sh            the gateway only
#   deploy/gateway/deploy.sh --engine   also restart Radiance (needed after changing its settings)
set -eu
cd "$(dirname "$0")/../.."
# Where the services and the studio look for the programs.
bin="$HOME/rust_proxy/bin"
export PATH="$HOME/.cargo/bin:$PATH"
conf="$HOME/.config/sarissio"
env="$conf/sarissio-gateway.env"
mkdir -p "$conf"
# The settings used to live under other names; the old files go once the new setup answers.
old_env="$HOME/rust_proxy/agent.env"
old_yaml="$HOME/engine_trials/radiance_serve.yaml"
if [ ! -f "$env" ] && [ -f "$old_env" ]; then cp -p "$old_env" "$env"; fi
[ -f "$env" ] || { echo "write LISTEN=address:port into $env first"; exit 1; }
[ -f "$conf/sarissio-engine.yaml" ] || cp -p "$old_yaml" "$conf/sarissio-engine.yaml"
# Read, not run: the file is for systemd, where a value may hold spaces.
LISTEN=$(sed -n 's/^LISTEN=//p' "$env")
grep -q '^CONTEXT=' "$env" || echo CONTEXT=262144 >>"$env"
grep -q '^THRESHOLD=' "$env" || echo THRESHOLD=0.6 >>"$env"

cargo test --offline --quiet >/dev/null
cargo build --offline --release --quiet

running=$(curl -s -m 3 http://127.0.0.1:25603/metrics | grep -E '^vllm:num_requests_running' | awk '{print $2}')
[ "${running:-0}" = 0 ] || { echo "the model is answering $running request(s); try again after"; exit 1; }

mkdir -p "$bin" "$HOME/.config/systemd/user"
[ -f "$bin/agent-proxy" ] && cp "$bin/agent-proxy" "$bin/agent-proxy.previous"
cp target/release/agent-proxy "$bin/agent-proxy.new"
mv "$bin/agent-proxy.new" "$bin/agent-proxy"
# The desktop app runs this one over SSH.
cp target/release/agent-studio "$bin/agent-studio.new"
mv "$bin/agent-studio.new" "$bin/agent-studio"
units="$HOME/.config/systemd/user"
[ -f "$units/agent-proxy.service" ] && cp "$units/agent-proxy.service" "$units/agent-proxy.service.previous"
cp deploy/gateway/*.service "$units/"
systemctl --user daemon-reload
[ "${1:-}" = --engine ] && systemctl --user stop agent-radiance
systemctl --user start agent-radiance
for _ in $(seq 450); do
  curl -s -m 2 http://127.0.0.1:25603/metrics | grep -q '^radiance:' && break
  sleep 2
done
curl -s -m 2 http://127.0.0.1:25603/metrics | grep -q '^radiance:' ||
  { echo "Radiance did not come up; see: journalctl --user -u agent-radiance"; exit 1; }
systemctl --user restart agent-proxy
sleep 1
if ! curl -s -m 3 "http://$LISTEN/health" >/dev/null; then
  # The old program does not know new options, so it comes back with its old unit.
  cp "$bin/agent-proxy.previous" "$bin/agent-proxy"
  cp "$units/agent-proxy.service.previous" "$units/agent-proxy.service"
  systemctl --user daemon-reload
  systemctl --user restart agent-proxy
  echo "the new gateway did not answer; the previous one is back"
  exit 1
fi
rm -f "$old_env" "$old_yaml"
echo "gateway: $(curl -s -m 3 "http://$LISTEN/health")"
