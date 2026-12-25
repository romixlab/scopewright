---
id: AI-32
title: Agent on another PC
status: done
summary: A tile starts an agent on another PC over ssh; it works in the open projects through the tailnet.
code:
  - crates/domain/sw_agent/src/proof.rs
  - crates/domain/sw_agent/src/remote.rs
  - crates/domain/sw_agent/src/remote_bridge.rs
  - crates/domain/sw_agent/src/remote_end.rs
  - crates/domain/sw_agent/src/life/door.rs
  - crates/domain/sw_commands/src/reaching.rs
  - crates/faces/sw_serve/src/handshake.rs
  - crates/faces/sw_serve/src/outside.rs
  - crates/faces/sw_serve/src/bridge.rs
  - crates/ui/sw_agent_ui/src/start/remote.rs
  - crates/ui/sw_agent_ui/src/start/native/remote.rs
tests:
  - crates/faces/sw_serve/tests/it/outside.rs
  - crates/faces/sw_serve/tests/it/reach.rs
  - crates/tests/sw_fake_agent/tests/it/remote.rs
---

- The start page's part "On another PC" takes a host of the ssh settings or `user@host`, a command, a folder there and a
  name. Started ones are kept on this PC only: start again, edit, forget. A project never names the PC:
  it keeps the agent, its comments and its acts under the name without it, `Claude` or `Claude 2`.
- `ssh -t` runs in the tile. The person's ssh settings hold; ssh asks about an unknown host or a password in the terminal.
- Scopewright knows nothing of logins. The command may be `claude`, `codex`, a script or a wrapper. Claude and Codex get
  the arguments that connect them; any command finds these variables:

| Variable | What |
|---|---|
| `SCOPEWRIGHT_MCP_CONFIG` | A file with the MCP server, as Claude Code takes it with `--mcp-config` |
| `SCOPEWRIGHT_MCP` | The command line of the MCP server |
| `SCOPEWRIGHT_ADDRESS`, `SCOPEWRIGHT_TILE` | The app's address and the tile's token |
| `SCOPEWRIGHT_RUN` | The folder of the start, removed at its end |

- The way back goes over the tailnet. The app listens on its tailnet address alone, from `mcp.remote_port` (47290) up, while
  a remote agent runs; with none, nothing listens.
- The MCP server there is `scopewright mcp` where it is installed and its help says that it proves the token, else `socat`
  or `nc` with `sha256sum`, `shasum` or `openssl`.
- The agent is named with its PC, `Claude@build-1`, and its start text says that it sees that PC's files, not this one's.
- A lost connection ends the agent. The tile says so, and Resume goes on with the conversation by its id.
- A start ends first what still runs there of its tile: with a hang-up, then harder. Where it cannot, it says so in the
  terminal and waits for Enter. It finds the run by a random mark of the tile, which this PC keeps,
  in plain files in the user's own folders, never through a link.
- The start is disabled with the reason: no ssh, no tailnet, or agents turned off in the settings.

What guards the port:

- A connection first proves within 10 seconds that it knows the token of a running remote tile, or it is closed. Nothing
  else is read before.
- The app proves the same to the bridge before that, by SHA-256 over the token and a random number of each end. The token
  itself is never sent over the connection, and a bridge that reached another program tells it nothing.
- A token holds for the address that used it first, until its program ends.
- A token of an agent of this PC opens nothing from outside.
- The right token always gets in. A wrong one is closed without a word after a second, which slows no other connection, also
  none of the same address. The log tells 10 a minute of each address.
- At most 64 connections may be without a token at once. For one more, the address with the most of them loses its oldest.
- The token goes over the terminal with its echo off, into a file only the user there reads. It is in no argument and no log.
- Whoever has the user's account on the other PC can read the token and act as that agent while it runs. The policy still
  asks the person about its calls, as for any agent (AI-3).
- Agents of other PCs have at most 32 connections together and none of the places of this PC's agents. One tile's agent has
  at most 8, wherever it runs.

What bounds the agent there:

- A script it starts sits in its tile and ends with the project it started in, also after the agent left.
- It and its scripts read and write files only inside the app's folders, whatever `agents.*` says (AI-9). A refused path
  has one answer, whether or not a file lies there.
- Opening or comparing projects asks the person each time, whatever was granted (AI-3).
- It keeps a tab on the project of the call alone, as every agent in a tile.
- It works in every open project as an agent of this PC does (AI-27). It is told their numbers and names, never the paths of
  their files. Of terminals, script runs, actors, grants and questions it sees its own alone. The recent and unsaved
  projects are an empty list for it. A suggested path, the files of an export, its own questions and a script's output name a file without its place on this PC. It stops itself and its scripts alone.
- When its program ends, its connections, grants, waiting calls, tabs and scripts end too, as for every agent. A new agent
  under its name starts with none of them.

Missing: PCs outside the tailnet, by a port that ssh forwards. On Windows the firewall must let the port in.
