# Sarissio: history and desktop app

Runs on the Mac. One Rust binary with no crates from outside: it links the system's SQLite and
uses the proxy's JSON code.

- `sarissio mcp`: lets opencode search past chats (MCP, stdio): opencode's own, plus imported Claude Code ones.
- `sarissio app`: serves `web/` (React, Tailwind, shadcn/ui), a local studio for the server: live state,
  requests, logs, models and settings, plus chat search, a shared pool view and Claude Code import. Each
  page has its own address. Its layout follows `design/sarissio.html`; only what has real data behind it
  is built. The page is built into the binary, so build it first.
- The server is controlled over SSH through `agent-studio` (in `../rust_proxy`); no control port is opened.
- Imported chats: `~/.local/share/agent-history/history.db` (readable only by you).

```
(cd web && npm install --ignore-scripts && npm run build)    # once, and after changing the page
cargo build --release --offline
./target/release/sarissio app --ssh <user>@<server> --ssh-key ~/.ssh/<key> --open
```

## Privacy

- The app listens on `127.0.0.1` only. Requests need a token that only its own page has.
- Nothing is imported until you pick a project. "Delete" removes it from the index, not from Claude Code.
- Keys, tokens and passwords are removed by pattern before storing. Patterns can miss things.
- What the model finds by searching is sent to the model server, unencrypted on your network.
- Not stored: thinking, images, file contents, injected messages.

## opencode

In `~/.config/opencode/opencode.json` under `mcp.servers.history` (`codemode: false`).
Turn off with `"disabled": true`.

## Tests

```
cargo test --offline
```
