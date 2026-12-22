# Sarissio

A server studio for coding agents on one GPU. It puts a gateway, a control helper and a web
app around the [Radiance](https://codeberg.org/StillDeadcode/radiance) inference engine,
which is used unmodified (Apache-2.0, a separate project; it is not part of this repository).

```
agents (opencode, Claude Code, ...) ──> gateway ──> Radiance
browser ──> studio ──> control helper ──> systemd, settings, logs
your computer ── sync ──> studio (past chats, secrets removed)
```

## What is here

| Folder | Program | What it does |
|---|---|---|
| `crates/gateway` | `sarissio-gateway` | Keeps long chats inside the context window, passes on only the model routes, shows health and status pages. |
| `crates/control` | `sarissio-control` | State, start and stop, settings with rollback, logs and history. It takes only listed actions. |
| `crates/studio` | `sarissio` | The web app, accounts, chat sync, and an MCP tool that searches past chats. |
| `crates/common` | | JSON, SQLite and the few things the programs share. |
| `web` | | The web app's pages (React, Tailwind, shadcn/ui), built into `sarissio`. |
| `install.sh`, `deploy` | | The installer, the systemd units and a script to push from another computer. |

The Rust code uses no crates from outside. It links the system's SQLite, and on Linux also
OpenSSL's libcrypto (for password hashing), so both need their development packages.

## Build and test

```
(cd web && npm install --ignore-scripts && npm run build)
cargo build --release
cargo test
```

## Install on the server

The server is Linux with systemd user units, Rust, and the SQLite and OpenSSL development
packages. It also needs npm, unless you copy it a built `web/dist` (as `deploy/push.sh` does). Build [Radiance](https://codeberg.org/StillDeadcode/radiance) in a
folder of your choice, next to your converted model, and write its settings to
`~/.config/sarissio/sarissio-engine.yaml` (see `deploy/sarissio-engine.example.yaml`). Then:

```
./install.sh --engine-dir ~/engine
```

It tests, builds and installs the three programs into `~/.local/bin`, sets up the services
`sarissio-engine`, `sarissio-gateway` and `sarissio-web`, and checks that each answers. If
one does not, the previous version is put back. Run `./install.sh` again to update, and add
`--restart-engine` after changing the engine's settings. No sudo is used.

From another computer, `deploy/push.sh user@server [ssh-key]` builds the page and the sync
program, copies the source to `~/.local/share/sarissio/source` and runs the installer.

## Update from the web app

When the server was installed from a git checkout, **Settings > Updates** checks that
checkout's upstream branch, lists the new commits and installs them with `install.sh`.
The server must be able to fetch without a password (for a private repository, a read-only
deploy key) and needs npm. Anyone who can sign in to the web app can start an update, so
whoever can push to that branch can run code on the server.

## Models from Hugging Face

The Models page lists the public repositories under
[huggingface.co/sarissio](https://huggingface.co/sarissio) and downloads from them only.
A repository needs one `.rad` file per model; its card's `pipeline_tag`, `tags`
(`vision`, `reasoning`) and `base_model` become the tags shown. Downloads run on the server,
resume where they stopped, and are checked against the checksum Hugging Face publishes.

## Run the studio on your computer

```
./target/release/sarissio app --ssh <user>@<server> --ssh-key ~/.ssh/<key> --open
```

The server is controlled over SSH; no control port is opened.

## Sync chats from a computer

Make a sync key in the web app, then:

```
./target/release/sarissio sync --server http://<server>:25600
```

No chat text is sent until you switch a project on in the web app. Before that, the program
sends the computer's name and the list of projects with their chat counts and sizes, so that
you can choose.

## Search past chats from an agent

`sarissio mcp` is an MCP server (stdio) with `search` and `read` over opencode's chats and
imported Claude Code chats. In opencode, add it to `~/.config/opencode/opencode.json`
under `mcp.servers.history` with `codemode: false`.

## Privacy and limits

- The studio asks for a username and password. The sync program has its own key.
- Traffic is plain HTTP. Use it on a network you trust, or put TLS in front.
- Keys, tokens and passwords are removed from chats by pattern before storing. Patterns can miss things.
- Stored: what you wrote, the answers, commands, edited paths, the first 500 characters of each
  edit or written file, questions and the end of errors. Not stored: thinking, images, files
  read by the agent and injected messages.
- What an agent finds by searching is sent to the model server.
