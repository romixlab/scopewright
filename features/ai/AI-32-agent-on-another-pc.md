---
id: AI-32
title: Agent on another PC
status: done
summary: A tile starts an agent on another PC over ssh; it works in the open projects through the tailnet.
code:
  - crates/domain/sw_agent/src/far_look.rs
  - crates/domain/sw_agent/src/proof.rs
  - crates/domain/sw_agent/src/remote.rs
  - crates/domain/sw_agent/src/remote_bridge.rs
  - crates/domain/sw_agent/src/remote_end.rs
  - crates/domain/sw_agent/src/life/door.rs
  - crates/domain/sw_actors/src/seen.rs
  - crates/commands/sw_commands/src/far_reads.rs
  - crates/commands/sw_scripts/src/far.rs
  - crates/faces/sw_serve/src/handshake.rs
  - crates/faces/sw_serve/src/outside.rs
  - crates/faces/sw_serve/src/bridge.rs
  - crates/ui/sw_actors_ui/src/far_texts.rs
  - crates/ui/sw_agent_ui/src/start/pcs.rs
  - crates/ui/sw_agent_ui/src/start/looked.rs
  - crates/ui/sw_agent_ui/src/start/remote.rs
  - crates/ui/sw_agent_ui/src/start/native/look.rs
  - crates/ui/sw_agent_ui/src/start/native/remote.rs
tests:
  - crates/faces/sw_serve/tests/it/outside.rs
  - crates/faces/sw_serve/tests/it/reach.rs
  - crates/faces/sw_serve/tests/it/reads.rs
  - crates/product/scopewright/tests/it/always.rs
  - crates/ui/sw_agent_ui/src/start/there.rs
  - crates/tests/sw_fake_agent/tests/it/far_cards.rs
  - crates/tests/sw_fake_agent/tests/it/remote.rs
agents:
  area: agents
  can: Start an agent on another PC over ssh, which works in the projects open here.
  reach: [window]
  words: [remote, tailnet, server]
---

- "Runs on", on top of the panel (AI-38) and of the start page, picks this PC, one used before or a host of the ssh settings.
  The cards of Claude, Codex, Gemini and Shell then start there. A name that `ssh` could read as an option is not offered.
- Once a PC is picked the app looks there which of the programs its login shell finds: one `ssh` without a terminal, which
  asks nothing and takes in no unknown host key, for at most 10 seconds. One look runs at a time, and its answer holds while
  the app runs or until "Look again there". Nothing connects before a PC is picked.
- A program that is missing there is "not found", with the way to get it. Where the look does not get in, the cards stay on
  and say "ssh asks in the tile".
- Gemini takes no MCP server for one start, so it gets the variables below only: its settings there need the server. A shell
  gets them too, and no agent runs in it by itself.
- The start page's part "On another PC", for a command, folder or name of one's own, takes a host of the ssh settings or `user@host`, a command, a folder there and a
  name. Started ones are kept on this PC only: start again, edit, forget. A project never names the PC:
  it keeps the agent, its comments and its acts under the name without it, `Claude` or `Claude 2`.
- `ssh -t` runs in the tile. The person's ssh settings hold; ssh asks about an unknown host or a password in the terminal.
- Scopewright knows nothing of logins. The command may be `claude`, `codex`, `gemini`, a script or a wrapper. Claude and Codex get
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
- It and its scripts may do here what an agent of this PC may: the same questions (AI-3), the same settings `agents.*` and
  `exports.*` (AI-9), the same programs (FILE-15). The policy refuses it what it refuses that one, and only a person grants.
- Before it reads a file of this PC outside the app's folders it asks, whatever `agents.read_anywhere` says; with that off
  the file is refused, as for every agent. Free are the projects, sounds, imports and layouts folders and the projects that
  are open. The question names the PC, the agent and the whole path, links resolved, and the command reads the file that was
  judged. A yes is for one call; "Always on this PC" keeps the reading of files for that program on that PC (AI-42).
- A missing file asks as one that is there. A list of questions shows the path to a person alone.
- A script holds text of an agent on another PC once one wrote any of it, until its text is empty. A run of it asks in the
  same way for each file outside the folders, whoever starts it, and that agent's kept yes covers it. With text of several
  such agents no yes is kept. Which texts these are is kept on this PC, in `library/far-scripts.txt`, also after a restart. It
  holds 32,768 texts, each revision being one. A list that does not read, or was full when one more came, makes every script
  whose text it does not name ask. Settings, Agents shows how full it is. A person alone can clear it there, after a question
  that says what it means: every text written so far loses its mark, so a run of it reads files outside the folders unasked.
  What such an agent writes afterwards is marked again. A text changed outside the app is not known as theirs.
- A chart by command that names files (AI-43) asks for one outside the folders; one call reads no second one.
  `charts.tiles` leaves out an open chart of such a file.
- A project that refers to one outside those folders opens for it only once a person has that one open, or keeps a yes to
  reading files. All of this has one place, `sw_commands/src/far_reads.rs`: a command it does not know reads nothing outside.
- A question names its PC. A grant for the agent of this PC does not hold for it, nor the other way round.
- It keeps a tab on the project of the call alone, as every agent in a tile.
- It works in every open project as an agent of this PC does (AI-27) and sees the recent and the unsaved ones. Of
  terminals, script runs, actors, grants and questions it sees its own alone. It stops itself and its scripts alone.
- When its program ends, its connections, grants, waiting calls, tabs and scripts end too, as for every agent. A new agent
  under its name starts with none of them.

Missing: PCs outside the tailnet, by a port that ssh forwards. On Windows the firewall must let the port in.
