---
id: AI-38
title: Agent panel on the left rail
status: done
summary: The left rail's Agent icon opens a short panel that starts an agent in a tile.
code:
  - crates/ui/sw_agent_ui/src/start/panel.rs
  - crates/ui/sw_agent_ui/src/start/cards.rs
  - crates/ui/sw_agent_ui/src/start/place.rs
  - crates/ui/sw_agent_ui/src/start/pcs.rs
  - crates/ui/sw_agent_ui/src/sign.rs
  - crates/ui/sw_agent_ui/src/start/shared.rs
  - crates/product/scopewright/src/agent_panel.rs
  - crates/product/scopewright/src/app/placing.rs
tests:
  - crates/ui/sw_agent_ui/src/start/looks.rs
  - crates/ui/sw_agent_ui/src/start/there.rs
  - crates/product/scopewright/tests/it/agent_panel.rs
agents:
  inside: the panel that starts the agents AI-25 tells
---

- "Runs on" on top picks the PC the cards start programs on: this one, or another (AI-32). Three others show, the picked one
  always; the rest lies under a fold with a search. A line tells how the look there stands, with a button to look again.
- Under it a card goes on with the agent used last that has ended: it opens its tile and its conversation. The card names the
  program and its folder or PC. An agent that runs is not offered. When its tile lies in another window, that window comes to
  the front and the agent goes on there, for that window's project. A tile that no window has opens in the window clicked.
- Under it a tile each for Claude, Codex, Gemini and Shell, two in a row, four in a wide panel. A click opens a new tile and
  starts the program there.
- A tile says "starting" while its program starts, "on build" or "ssh asks in the tile" for another PC, and
  "not found" for a missing one, with "Get it" to the page that tells how to install it. The panel looks at this PC again as
  the person comes back. One that cannot start has a dashed edge, and its tooltip says why.
- The signs are drawn for this app: a pen nib, braces, a pair of pillars, a prompt; none is a maker's logo. A program without
  one gets two letters on a chip. The start page (AI-26) and the tile's tab (AI-25) show them too. Their colours never say
  how a program does.
- The last line names the folder and the PC. A click opens the folder's field. It is the folder a program starts in: the
  project's, unless the person typed another for it (AI-26). On another PC it is the one used there last, else the home
  folder there.
- The gear, "All settings", opens the start page (AI-26) in a tile, or brings the open one to the front.
- The About window says that the programs belong to their owners, who neither make nor endorse this app.
- The panel only starts agents. The tile (AI-25) runs them, and the Agents window lists them.
- The start pages and panels of all windows share their settings: a project's folder, the other PC, the files named for
  programs. A tile that ran a program before keeps its own folder.
- Each window has its panel, for the project it shows.
- In a browser the panel is there, its starts off with the reason.
