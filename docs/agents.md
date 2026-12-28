# Coding agents

## Open an agent on your server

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

## Codex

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

Tried with Codex 0.36.0 on Radiance. Radiance accepts function tools only and refuses a request
that carries another kind, so a newer Codex may need those tools switched off.

## Choose a model from the agent

A request that names a downloaded model, by its file's name without `.rad`
(`GET /v1/models` lists them), loads it first. That takes some seconds and empties the prompt
cache. The name `qwen4`, and any name that is not a model here, mean whatever is loaded. A
switch is refused while another request is running, so two agents that want different models
take turns. Anyone who can use the gateway can switch the model: set an API key if that
matters.
