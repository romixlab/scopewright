---
id: AI-38
title: Agent panel on the left rail
status: done
summary: The left rail's Agent icon opens a short panel that starts an agent in a tile.
code:
  - crates/ui/sw_agent_ui/src/start/panel.rs
  - crates/ui/sw_agent_ui/src/start/shared.rs
  - crates/product/scopewright/src/agent_panel.rs
tests:
  - crates/product/scopewright/tests/it/agent_panel.rs
---

- A button each for Claude, Codex, Gemini and Shell. A click opens a new tile and starts the program there. One that cannot
  start is off, and its tooltip says why.
- "Go on with the last one" opens the tile of the agent started last that has ended, and goes on with its conversation. The
  line under it names the program and its folder or PC. An agent that runs, or whose text is in another project's tile, is
  not offered.
- "Runs on" picks this PC or one where an agent was started before (AI-32). There the panel starts Claude and Codex.
- "Folder" is the folder a program starts in: the project's, unless the person typed another for it (AI-26). On another PC
  it is the one used there last, else the home folder there.
- "All settings" opens the start page (AI-26) in a tile, or brings the open one to the front.
- The panel only starts agents. The tile (AI-25) runs them, and the Agents window lists them.
- The start pages and panels of all windows share their settings: a project's folder, the other PC, the files named for
  programs. A tile that ran a program before keeps its own folder.
- Each window has its panel, for the project it shows.
- In a browser the panel is there, its starts off with the reason.
