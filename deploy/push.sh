#!/bin/sh
# Run on the Mac: build the page and the sync program, copy to the server, deploy there.
# usage: deploy/push.sh user@server [ssh-key] [install.sh options]
set -eu
cd "$(dirname "$0")/.."
server=$1
key=${2:-}
shift $(($# > 1 ? 2 : 1))
ssh_cmd="ssh${key:+ -i $key}"
(cd web && npm run build)
PATH="$HOME/.cargo/bin:$PATH" cargo build --offline --release --quiet
mkdir -p dist && cp target/release/sarissio dist/sarissio-macos-arm64
rsync -a --exclude /target --exclude /web/node_modules --exclude /.git -e "$ssh_cmd" ./ "$server:sarissio/"
$ssh_cmd "$server" sarissio/install.sh "$@"
