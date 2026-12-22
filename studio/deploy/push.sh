#!/bin/sh
# Run on the Mac: build the page and the sync program, copy to the server, deploy there.
# usage: deploy/push.sh user@server [ssh-key]
set -eu
cd "$(dirname "$0")/.."
server=$1
ssh_cmd="ssh${2:+ -i $2}"
(cd web && npm run build)
PATH="$HOME/.cargo/bin:$PATH" cargo build --offline --release --quiet
mkdir -p dist && cp target/release/sarissio dist/sarissio-macos-arm64
rsync -a --exclude /target --exclude /web/node_modules --exclude /old_python --exclude /design --exclude /ui_prompts.md -e "$ssh_cmd" ./ "$server:history_search/"
$ssh_cmd "$server" history_search/deploy/deploy.sh
