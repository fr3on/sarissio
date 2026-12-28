# Chat history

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

The key only reads, and the sync key does not open this address. Unless HTTPS is on in Settings, it travels
over plain HTTP with your chats, so use it on a network you trust. To keep the traffic encrypted, or without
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

## Privacy

- The studio asks for a username and password. The sync program has its own key.
- Keys, tokens and passwords are removed from chats by pattern before storing. Patterns can miss things.
- Stored: what you wrote, the answers, commands, edited paths, the first 500 characters of each
  edit or written file, questions and the end of errors. Not stored: thinking, images, files
  read by the agent and injected messages.
- What an agent finds by searching is sent to the model server.
