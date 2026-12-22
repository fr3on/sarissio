#!/bin/sh
# Build and (re)start the web app. Run on the server after copying history_search
# (with web/dist built) beside rust_proxy.
set -eu
cd "$(dirname "$0")/.."
PATH="$HOME/.cargo/bin:$PATH"
[ -f web/dist/index.html ] || { echo "web/dist is missing: build the page first" >&2; exit 1; }
cargo test --offline --quiet
cargo build --offline --release --quiet
env_file="$HOME/.config/sarissio/sarissio-web.env"
if [ ! -f "$env_file" ]; then
  ip=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
  mkdir -p "$(dirname "$env_file")"
  printf 'SARISSIO_LISTEN=%s:25600\nSARISSIO_NAME=%s:25600\n' "$ip" "$(hostname -s).local" > "$env_file"
fi
install -D -m 644 deploy/sarissio-web.service "$HOME/.config/systemd/user/sarissio-web.service"
systemctl --user daemon-reload
systemctl --user enable --quiet sarissio-web
systemctl --user restart sarissio-web
sleep 1
systemctl --user is-active sarissio-web
. "$env_file"
echo "web app: http://$SARISSIO_LISTEN/"
