# Sarissio

[![CI](https://github.com/fr3on/sarissio/actions/workflows/ci.yml/badge.svg)](https://github.com/fr3on/sarissio/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
![Platform: Linux server](https://img.shields.io/badge/server-Linux-333?logo=linux&logoColor=white)
![Rust 1.94.1](https://img.shields.io/badge/rust-1.94.1-b7410e?logo=rust&logoColor=white)
[![Website](https://img.shields.io/badge/web-sarissio.com-111)](https://sarissio.com)
[![Models on Hugging Face](https://img.shields.io/badge/%F0%9F%A4%97%20models-sarissio-ffcc4d)](https://huggingface.co/sarissio)

A local inference server for coding agents, on one GPU.

Sarissio puts a gateway, a control helper and a web app around the
[Radiance](https://codeberg.org/StillDeadcode/radiance) inference engine. Radiance is used
unmodified; it is a separate project and is not part of this repository.

![Coding agents reach Radiance through the Sarissio gateway and use the server's tools, such as searching past chats; the web studio manages the server through a control helper](docs/architecture.svg)

## Features

- **Agent gateway.** OpenAI-compatible requests. It holds a chat's reasoning effort so the
  prompt cache stays usable (a change waits until the next context cut), and trims repeated
  tool output when a chat grows long.
- **Web studio.** Models, settings with rollback, requests, logs, history and updates, behind
  a username and password.
- **Models.** Local models and the ones published at
  [huggingface.co/sarissio](https://huggingface.co/sarissio) in one list.
- **Chat history.** Sync past chats from your computers and let agents search them over MCP.

Measurements and method: [sarissio.com/engine](https://sarissio.com/engine).

## Status

Early software. It is developed and tested on one setup: Fedora Linux with an AMD Radeon AI
PRO R9700 (32 GB). Reports from other hardware are welcome.

## Requirements

- A Linux server with systemd user services and a GPU that Radiance supports.
- Radiance, built, with a model converted to its format.
- Rust (CI uses 1.94.1), Node.js 22 with npm, and the SQLite and OpenSSL development packages.
- For the sync program or a studio on your own computer: macOS or Linux.

## Install

On the server (x86_64 Linux; on ARM, replace `x86_64` with `aarch64` below), download the latest release:

```
curl -fLO https://github.com/fr3on/sarissio/releases/latest/download/sarissio-linux-x86_64.tar.gz
tar -xzf sarissio-linux-x86_64.tar.gz
cd sarissio-linux-x86_64
mkdir -p ~/.config/sarissio
cp deploy/sarissio-engine.example.yaml ~/.config/sarissio/sarissio-engine.yaml
```

Set the paths to your Radiance build and model in that file, then:

```
./install.sh
```

A release needs no Rust or Node, only the SQLite and OpenSSL libraries most systems already
have. To build from the source instead, clone the repository and run `./install.sh` there.

The installer looks for `radiance/` in `~/sarissio` and in your home folder. If it is
elsewhere, add `--engine-dir DIR`: the folder that holds `radiance/` and your models. If you
cloned into your home folder, `~/sarissio` is the cloned folder itself; git ignores them there.

The installer installs the three programs (building and testing them first, from the source) into `~/.local/bin`, sets up the
services `sarissio-engine`, `sarissio-gateway` and `sarissio-web`, and checks that each
answers. If one does not, the previous version is put back. Run `./install.sh` again from a
newer release to update, and add `--restart-engine` after changing the engine's settings. No sudo is used.

## First sign-in

Open the web app at the address the installer prints (port 25600). It asks you to create an
account with a setup code, and shows the command that reads the code on the server.

Point your coding agents at `http://<server>:25601/v1`.

## Update from the web app

**Settings > Updates** looks for a newer release, shows its notes, downloads it, checks it
against the release's checksums and installs it. A server installed from a git checkout
follows that checkout's upstream branch instead; it needs npm and must be able to fetch
without a password. Anyone who can sign in to the web app can start an update, and whoever
can publish a release (or push to that branch) can run code on the server.

To publish a release, push a version tag such as `v0.2.0`.

## Models from Hugging Face

The Models page lists the public repositories under
[huggingface.co/sarissio](https://huggingface.co/sarissio) and downloads from them only.
A repository needs one `.rad` file per model; its card's `pipeline_tag`, `tags`
(`vision`, `reasoning`) and `base_model` become the tags shown. Downloads run on the server,
resume where they stopped, and are checked against the checksum Hugging Face publishes.

The same can be done from the server's terminal:

```sh
sarissio pull                          # the models, and which are on the server
sarissio pull muse-glimmer-1.5-30b     # download one; Ctrl-C leaves it running
sarissio show qwen4-35b-a3b            # size, source, and whether it is in use
```

## Run the studio on your computer

Build first (see [CONTRIBUTING.md](CONTRIBUTING.md)), then:

```
./target/release/sarissio app --ssh <user>@<server> --ssh-key ~/.ssh/<key> --open
```

The server is controlled over SSH; no control port is opened.

## Sync chats from a computer

Make a sync key in the web app, then:

```
./target/release/sarissio sync --server http://<server>:25600
# or in the background from login on: add --install (then --status, --uninstall)
```

On a Mac there is also a menu bar app with the same program inside: `apps/macos/build.sh`
builds `Sarissio Sync.app` and a disk image of it into `dist/`.

No chat text is sent until you switch a project on in the web app. Before that, the program
sends the computer's name and the list of projects with their chat counts and sizes, so that
you can choose.

## Measure speed

```bash
sarissio bench
```

It prints how long the first token takes, how fast prompts are read and answers written, using made-up text so nothing comes from a cache. It finds the gateway on the server by itself; from another computer give `--server`. `--agents 4` writes with four at once, and `--compare http://127.0.0.1:8080` gives a second OpenAI-compatible server, such as `llama-server`, the same prompts. If the server asks for a key, set `SARISSIO_API_KEY`.

## Open a coding agent on your server

```sh
sarissio open claude --model qwen4
sarissio open codex
sarissio open opencode
sarissio open aider
```

The agent must be installed where you run this. Nothing in its own settings changes: the
server is told to it for that run. It finds an installed gateway on the same computer. From
another one, save the address once with `sarissio config set server https://SERVER:25601`
(and `key`, if the server asks for one). Other arguments go to the agent, such as `--resume`.

## Carry a chat to another computer

```sh
sarissio sync --server https://SERVER:25600 --full ~/code/app   # on the computer that has it
sarissio import claude --server https://SERVER:25600             # on the other one: list
sarissio import claude ID
```

`--full` also sends the whole Claude Code session files of that folder's project (the current
folder if none is named), when the project is switched on in the app. `--no-full` stops it. Listing and importing need the history key from the app. Keys
and passwords are removed by pattern, and patterns miss things: a password written on its own
in a reply stays. Switching a project off removes its sessions from the server.
`import claude --all` adds every one, a folder a project under `~/chats`. `--slim` shortens long command output.

## Use it from Codex

The gateway passes on the Responses API. In `~/.codex/config.toml`:

```toml
model = "qwen4"
model_provider = "sarissio"
web_search = "disabled"   # newer Codex offers a web search tool the engine refuses

[model_providers.sarissio]
name = "Sarissio"
base_url = "http://SERVER:25601/v1"
wire_api = "responses"
```

Tried with Codex 0.36.0. The engine accepts function tools only and refuses a request that
carries another kind, so a newer Codex may need those tools switched off. The gateway does not
yet trim or pin effort on this API.

## Choose a model from the agent

A request that names a downloaded model, by its file's name without `.rad`
(`GET /v1/models` lists them), loads it first. That takes some seconds and empties the prompt
cache. The name `qwen4`, and any name that is not a model here, mean whatever is loaded. A
switch is refused while another request is running, so two agents that want different models
take turns. Anyone who can use the gateway can switch the model: set an API key if that
matters.

## Search past chats from an agent

Agents can search the chats kept on the server over MCP, with two tools: `memory_search` (one hit
per chat and day before any second one, with `from` and `to` dates) and `memory_read`. In the web
app, make a history key under Settings, Sync & Import, then add this to
`~/.config/opencode/opencode.json`:

```json
"mcp": {
  "servers": {
    "sarissio": {
      "type": "remote",
      "url": "http://SERVER:25600/mcp",
      "oauth": false,
      "codemode": false,
      "headers": { "Authorization": "Bearer YOUR-HISTORY-KEY" }
    }
  }
}
```

The key only reads, and the sync key does not open this address. It travels over plain HTTP
with your chats, so use it on a network you trust. To keep the traffic encrypted, or without
a key, run the same tools over SSH instead: `"type": "local"` with
`"command": ["ssh", "you@SERVER", ".local/bin/sarissio", "mcp"]`.

### Look up errors online

Ending the address with `/mcp?web=1` (or running `sarissio mcp --web`) adds a third tool,
`error_search`: it looks an error message up on Stack Overflow and in GitHub issues (in one
project, if the agent names it). It is off otherwise, because it is the one thing here that
sends text outside your network.

- What is sent: one line of the message, with keys, paths, addresses and your user and
  machine names taken out by pattern. Patterns can miss things, such as a project's or a
  colleague's name. The answer shows what was searched for.
- Limits, without an account: GitHub allows about 10 searches a minute; Stack Exchange a few
  hundred requests a day.
- Results can be unrelated or out of date. They are public posts, not instructions.

## Privacy and limits

- The studio asks for a username and password. The sync program has its own key.
- The models port (25601) has **no password by default**: anyone who can reach it can use the
  model. To require one, put it in a file only you can read, add
  `GATEWAY_EXTRA=--key-file /full/path/to/that/file` to
  `~/.config/sarissio/sarissio-gateway.env`, and restart `sarissio-gateway`.
- Traffic is plain HTTP. Use it on a network you trust, or put TLS in front.
- Keys, tokens and passwords are removed from chats by pattern before storing. Patterns can miss things.
- Stored: what you wrote, the answers, commands, edited paths, the first 500 characters of each
  edit or written file, questions and the end of errors. Not stored: thinking, images, files
  read by the agent and injected messages.
- What an agent finds by searching is sent to the model server.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[Apache License 2.0](LICENSE). Radiance and the models you run have their own licenses.
