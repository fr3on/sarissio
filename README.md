# Sarissio

[![CI](https://github.com/fr3on/sarissio/actions/workflows/ci.yml/badge.svg)](https://github.com/fr3on/sarissio/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
![Platform: Linux server](https://img.shields.io/badge/server-Linux-333?logo=linux&logoColor=white)
![Rust 1.94.1](https://img.shields.io/badge/rust-1.94.1-b7410e?logo=rust&logoColor=white)
[![Website](https://img.shields.io/badge/web-sarissio.com-111)](https://sarissio.com)
[![Models on Hugging Face](https://img.shields.io/badge/%F0%9F%A4%97%20models-sarissio-ffcc4d)](https://huggingface.co/sarissio)

A local inference server for coding agents, on one GPU.

Sarissio puts a gateway, a control helper and a web app around an inference engine:
[Radiance](https://codeberg.org/StillDeadcode/radiance) on AMD cards, or
[SGLang](https://github.com/sgl-project/sglang) on NVIDIA cards. Both are separate projects and
are not part of this repository.

![Coding agents, a browser and the sync program connect to Sarissio on your server, which runs the engine on your GPU: Radiance on AMD or SGLang on NVIDIA](docs/architecture.svg)

## Features

- **Agent gateway.** The OpenAI chat and Responses APIs and the Anthropic Messages API. It keeps
  a chat's reasoning effort steady so the prompt cache stays usable, and trims repeated tool
  output when a chat grows long.
- **Web studio.** Models, settings with rollback, requests, logs, history and updates, behind a
  username and password.
- **Models.** Local models and the ones published at
  [huggingface.co/sarissio](https://huggingface.co/sarissio) in one list.
- **Chat history.** Sync past chats from your computers and let agents search them over MCP.

Measurements and method: [sarissio.com/engine](https://sarissio.com/engine).

## Tested on

Early software. Reports from other hardware are welcome.

| Machine | Card | Engine |
|---|---|---|
| x86_64, Fedora | AMD Radeon AI PRO R9700, 32 GB | Radiance |
| aarch64 | NVIDIA GH200 | SGLang 1.0.1 |

## Install

You need a Linux server with systemd user services, and:

- **AMD:** Radiance 2.14.0, built, and a model converted to its format. The installer says
  so if your build is older, and carries on.
- **NVIDIA:** the driver, and Python 3 with `venv`. SGLang is installed from the app.

On an ARM server there is nothing to download yet: release 0.3.0 is x86_64 only. Run
`curl -fsSL https://sarissio.com/get.sh | sh` instead of the steps in this section. It builds
from the source, which needs git, curl, Rust, Node.js 22 with npm, and the SQLite and OpenSSL
development packages.

On an x86_64 server, download the latest release:

```bash
curl -fLO https://github.com/fr3on/sarissio/releases/latest/download/sarissio-linux-x86_64.tar.gz
tar -xzf sarissio-linux-x86_64.tar.gz
cd sarissio-linux-x86_64
```

With Radiance, first copy the example settings and set the paths to your build and model in them:

```bash
mkdir -p ~/.config/sarissio && cp deploy/sarissio-engine.example.yaml ~/.config/sarissio/sarissio-engine.yaml
```

Then install. No sudo is used:

```bash
./install.sh
```

The installer puts the programs in `~/.local/bin`, sets up the services and checks that they
answer. If one does not, the previous version is put back. It looks for `radiance/` in
`~/sarissio` and in your home folder; `--engine-dir DIR` names another. After changing the
engine's settings, add `--restart-engine`.

A release needs only the SQLite and OpenSSL libraries most systems already have. To build from
the source, clone the repository and run `./install.sh` there; see
[CONTRIBUTING.md](CONTRIBUTING.md) for what that needs.

## First sign-in

Open the web app at the address the installer prints (port 25600). It asks you to create an
account with a setup code, and shows the command that reads the code on the server. On an NVIDIA
card, then install SGLang on the Engine page.

Point your coding agents at `http://<server>:25601/v1`, or run one against the server with
`sarissio open claude`.

## Security

- **Own domain name:** with no API key, the models port answers only to addresses and local
  names. To reach it by a domain of yours, turn on **API key**, or add `--name your.domain` to
  `GATEWAY_EXTRA` in `~/.config/sarissio/sarissio-gateway.env`.
- **The models port (25601) has no API key by default:** anyone who can reach it can use and
  switch the model. Turn on **API key** in Settings.
- **HTTPS is off by default.** Turn it on in Settings; it encrypts the app and the models port.
- Do not open any other port to the internet, the engine's included.

What chat sync stores, and what it removes first, is in [docs/chats.md](docs/chats.md#privacy).

## Documentation

- [Coding agents](docs/agents.md): open an agent, Codex, choosing a model.
- [Chat history](docs/chats.md): sync, move a chat, search from an agent, privacy.
- [Running the server](docs/server.md): updates, models, speed and load tests.
- [Contributing](CONTRIBUTING.md): the layout, building and testing.

## License

[Apache License 2.0](LICENSE). The engines and the models you run have their own licenses.
