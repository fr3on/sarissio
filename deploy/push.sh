#!/bin/sh
# Run on the Mac: build the page and the sync program, copy to the server, deploy there.
# usage: deploy/push.sh user@server [ssh-key] [install.sh options]
set -eu
cd "$(dirname "$0")/.."
server=$1
key=${2:-}
shift $(($# > 1 ? 2 : 1))
ssh_cmd="ssh${key:+ -i $key}"
# Copying over a git checkout would leave it dirty and stop updates from the web app.
if $ssh_cmd "$server" test -e sarissio/.git; then
  echo "sarissio/ on the server is a git checkout: update it from Settings > Updates, or pull there" >&2
  exit 1
fi
(cd web && npm run build)
PATH="$HOME/.cargo/bin:$PATH" cargo build --offline --release --quiet
mkdir -p dist && cp target/release/sarissio dist/sarissio-macos-arm64
git rev-parse HEAD > VERSION
rsync -a --exclude /target --exclude /web/node_modules --exclude /.git -e "$ssh_cmd" ./ "$server:sarissio/"
$ssh_cmd "$server" sarissio/install.sh "$@"
