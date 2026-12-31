---
id: AI-25
title: Agent tile
status: wip
summary: A coding agent such as Claude Code runs in a terminal in a tile, which belongs to the app and stays when projects close.
code:
  - crates/ui/sw_agent_ui/src/widget.rs
  - crates/ui/sw_agent_ui/src/title.rs
  - crates/ui/sw_agent_ui/src/foot.rs
  - crates/ui/sw_agent_ui/src/ended.rs
  - crates/ui/sw_agent_ui/src/question.rs
  - crates/ui/sw_agent_ui/src/area.rs
  - crates/ui/sw_agent_ui/src/running.rs
  - crates/domain/sw_agent/src/life.rs
  - crates/domain/sw_agent/src/kept.rs
  - crates/product/scopewright/src/app/agents.rs
  - crates/product/scopewright/src/agent_tiles.rs
tests:
  - crates/tests/sw_fake_agent/tests/it/tile.rs
  - crates/product/scopewright/tests/it/agent_panel.rs
  - crates/product/scopewright/tests/it/agent_tiles.rs
  - crates/domain/sw_agent/tests/it/life.rs
agents:
  area: agents
  can: Open a tile in which a coding agent, a shell or any command runs.
  reach: [layouts.open_widget#agent, window]
  lacks: The person picks the program in the tile and starts it.
  words: [terminal, Claude, Codex, Gemini]
---

The widget `agent` holds one agent. What it draws under its title is an `Area`: a terminal, `ve_terminal` over `ve_pty`.
Another view of an agent can take its place.

## The program

- One program per tile, at most `AGENTS_MAX` (16) in the app; one more is refused with that number.
- Title: the agent's name, one of its own ("Claude 2"), and its state as a badge with text. The states are working, waiting
  for you, done and failed. The state comes from the program's OSC 7501; without one from its notices (OSC 9), its bell and its MCP calls.
  A bell alone means waiting for you. Typing into the tile clears waiting and done.
- The terminal draws the icons of a Nerd Font, prompt signs and emoji from fonts bundled in the installed app. The web build
  leaves them out: 3.2 MB.
- A name read from a file is drawn as `sw_panels::shown_name` writes it: hidden and direction-turning characters by their
  number, at most 64 characters.
- The tab and the title show the program's sign beside its name (AI-38).
- The tab's light tells the connection and the state in one: green connected and at rest or done, blue working, amber
  waiting for you, red failed, grey not connected. Its card says both in words, with the projects it worked in (AI-30).
- What waits for the person has a row of its own under the terminal: a call to approve (AI-29), a connection that failed
  (AI-30). At all other times there is no row.
- The row comes and goes at once, never moves the terminal's first line, and stays 1 s after its cause. So calls in a row
  give the program one new size, and one more when they are over.
- The program goes on while its tile is on another page, tab or layout, and when the tile moves to another window: the
  tile is shown again within 2 s, or the program ends.
- The tile belongs to the app, not to a project: it keeps its place whichever project the window shows, and closing or
  switching a project ends no program. A tile beside a closing project's tiles moves to the window that stays.
- Closing a tile or the app while an agent works or waits asks once: one question that names all of
  them, "End them and close" or "Keep open". An idle or ended agent does not ask. A tile not drawn yet counts too.
- An end is a hang-up, then after 3 s a kill (`ve_pty`). The app waits for that at quit, no longer.
- An ended program keeps its text, with how it ended under it, Resume, Start again and Another program. Resume is off with
  the reason for a shell, a command, and an agent this PC knows no conversation of.

## What is kept

- The app's layout keeps the tile's place, preset and name, never a command line. This PC's `library/agents.json` keeps
  the conversation's id, folder, program path and typed command line. It holds `HERE_MAX` tiles, has mode 0600, and is
  written beside and renamed. Scrollback, environment and token are never saved.
- The app started again shows its agent tiles stopped, with Resume. Nothing starts by itself.
- A project of an earlier version may hold agent tiles of its own. The first time it opens they move to the app, at most 4,
  each as its preset alone under a new name (`scopewright/src/agent_tiles.rs`). None starts, and the project keeps none.
- The program may put up to 64 KiB on the clipboard; a toast names the agent, its PC when it
  is another one, and shows the start of the text. It never reads the clipboard.
- The web build shows the tile with its presets off: "Programs run in the installed app only".

## Not done

- Missing: a tile moved to a page behind while its program starts loses the program after 2 s.
- Missing: after a move, "working" stays until the program's next call, bell or notice.
- Not run yet: macOS.
