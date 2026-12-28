# Running the server

## Updates

`sarissio update` does the same from the terminal. **Settings > Updates** looks for a newer release, shows its notes, downloads it, checks it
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

Build first (see [CONTRIBUTING.md](../CONTRIBUTING.md)), then:

```
./target/release/sarissio app --ssh <user>@<server> --ssh-key ~/.ssh/<key> --open
```

The server is controlled over SSH; no control port is opened.

## Measure speed

```bash
sarissio bench
```

It prints how long the first token takes, how fast prompts are read and answers written, using made-up text so nothing comes from a cache. It finds the gateway on the server by itself; from another computer give `--server`. `--agents 4` writes with four at once, and `--compare http://127.0.0.1:8080` gives a second OpenAI-compatible server, such as `llama-server`, the same prompts. If the server asks for a key, set `SARISSIO_API_KEY`.

## Load test

`tests/gateway_load.py` checks a running gateway: its rules, each API, load and odd requests.
It sends real requests to the model, so run it when nobody else is using the server.

```bash
python3 tests/gateway_load.py --url http://SERVER:25601 --key-file /path/to/api-key
```

It needs an API key to be on. With HTTPS, add `--ca` with the server's `ca.pem`. `--only scale`
measures more agents and longer chats.
