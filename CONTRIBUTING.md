# Contributing

Contributions are accepted under the project's [Apache License 2.0](LICENSE).

## Layout

| Folder | Program | What it does |
|---|---|---|
| `crates/gateway` | `sarissio-gateway` | Keeps long chats inside the context window, passes on only the model routes, shows health and status pages. |
| `crates/control` | `sarissio-control` | State, start and stop, settings with rollback, logs and history. It takes only listed actions. |
| `crates/studio` | `sarissio` | The web app, accounts, chat sync, and the MCP tool that searches past chats. |
| `crates/common` | | JSON, SQLite and the few things the programs share. |
| `web` | | The web app's pages (React, Tailwind, shadcn/ui), built into `sarissio`. |
| `install.sh`, `deploy` | | The installer, the systemd units and the updater. |

## Build and test

You need Rust (CI uses 1.94.1), Node.js 22 with npm, and the SQLite and OpenSSL development
packages.

The web page is built first, because it is compiled into the program.

```
(cd web && npm ci --ignore-scripts && npm run build)
cargo build
cargo test
```

Before opening a pull request, run what CI runs:

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
bash tests/install.sh        # on Linux; uses a throwaway home and stand-in services
```

## Guidelines

- The Rust code uses no crates from outside. Please keep it that way, or explain in the pull
  request why one is worth it.
- Radiance is used unmodified. Changes to the engine belong in its own project.
- Code and comments are in English.
- One change per pull request, with a test when behavior changes.
- Never put chat text, keys or addresses of your own machines in code, tests or issues.

## Reporting a problem

Say what you did, what you expected and what happened, with your GPU and Linux version.
Remove keys and private text from logs before pasting them. For a security problem, do not
open a public issue: use GitHub's private vulnerability reporting on the repository.
