#!/bin/sh
# Build and (re)start the web app. Run on the server, from a copy of the repository
# with web/dist built.
set -eu
cd "$(dirname "$0")/../.."
PATH="$HOME/.cargo/bin:$PATH"
[ -f web/dist/index.html ] || { echo "web/dist is missing: build the page first" >&2; exit 1; }
cargo test --offline --quiet
cargo build --offline --release --quiet
# Where the service and an app on another computer look for it.
home_dir="$HOME/history_search"
install -D -m 755 target/release/sarissio "$home_dir/target/release/sarissio.new"
mv "$home_dir/target/release/sarissio.new" "$home_dir/target/release/sarissio"
# The sync program offered for download, if one was built for another computer.
[ ! -f dist/sarissio-macos-arm64 ] || install -D -m 755 dist/sarissio-macos-arm64 "$home_dir/dist/sarissio-macos-arm64"
env_file="$HOME/.config/sarissio/sarissio-web.env"
if [ ! -f "$env_file" ]; then
  ip=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
  mkdir -p "$(dirname "$env_file")"
  printf 'SARISSIO_LISTEN=%s:25600\nSARISSIO_NAME=%s:25600\n' "$ip" "$(hostname -s).local" > "$env_file"
fi
install -D -m 644 deploy/studio/sarissio-web.service "$HOME/.config/systemd/user/sarissio-web.service"
systemctl --user daemon-reload
systemctl --user enable --quiet sarissio-web
systemctl --user restart sarissio-web
sleep 1
systemctl --user is-active sarissio-web
. "$env_file"
echo "web app: http://$SARISSIO_LISTEN/"
