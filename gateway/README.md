# agent server

The server part of a coding-agent stack, built on [Radiance](https://codeberg.org/StillDeadcode/radiance) (Apache-2.0),
which runs the model. Rust, standard library only. History search and the desktop app are in `../history_search`.

## What it does

- Keeps the prompt cache: holds `reasoning_effort` at a chat's first value.
- Past 60% of the context, removes old thinking and repeated tool output, once, then keeps that cut.
- Keeps each chat's state apart, so agents and subagents do not disturb each other.
- Serves many requests at once; cancels the model's work when a client leaves.
- Passes on only the chat, completion, embedding, models, health and metrics routes; the model
  server's admin routes are not reachable through it.
- Status page at `/status`: model server state and the latest requests. Counts only, never text.
- Optional password (`--key-file`), off by default.

`agent-proxy --help` lists the options. `cargo test` runs the tests.

## Running it on the server

`opencode -> agent-proxy (LISTEN) -> Radiance (127.0.0.1:25603)`, both as systemd user services.

```
mkdir -p ~/.config/sarissio && echo "LISTEN=<address>:25601" > ~/.config/sarissio/sarissio-gateway.env    # once
./deploy/deploy.sh                          # build, test, install, restart the proxy
./deploy/deploy.sh --engine                 # also restart Radiance, after changing its settings
journalctl --user -u agent-radiance         # logs (or agent-proxy)
systemctl --user enable agent-radiance agent-proxy    # start after a reboot
```

The previous binary is kept as `bin/agent-proxy.previous`.

Radiance's settings are in `~/.config/sarissio/sarissio-engine.yaml`; `max-num-seqs: 8` is how many
requests it works on at once. Its model file and build are outside this folder.

## Known limits

- Stopping the proxy cuts requests in progress.
- No HTTPS. Without a password anyone on the network can use it.
- A stopped Radiance holds port 25603 for about a minute, so restarts take that long.

## Management

`agent-studio` (`src/bin/agent-studio.rs`) is what the desktop app runs over SSH: state, start/stop, start at boot, settings
and logs. It accepts only those actions and checked values, and opens no port. A settings change that
leaves the engine unable to answer is undone. The proxy's `--context` and `--threshold` come from
`sarissio-gateway.env`.
