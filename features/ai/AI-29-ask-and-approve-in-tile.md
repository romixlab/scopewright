---
id: AI-29
title: Ask and approve in the tile
status: wip
summary: The approvals an agent waits for show on its tile, and the timeline hands spans and lanes to its prompt.
code:
  - crates/ui/sw_agent_ui/src/strip.rs
  - crates/ui/sw_agent_ui/src/foot.rs
  - crates/ui/sw_agent_ui/src/ask.rs
  - crates/domain/sw_agent/src/ask.rs
  - crates/commands/sw_links/src/hand_over.rs
  - crates/ui/sw_timeline_ui/src/ask.rs
  - crates/ui/sw_timeline_ui/src/menus.rs
  - crates/ui/sw_actors_ui/src/waiting.rs
tests:
  - crates/tests/sw_fake_agent/tests/it/strip.rs
  - crates/tests/sw_fake_agent/tests/it/ask.rs
  - crates/tests/sw_commands_tests/tests/it/agents.rs
agents:
  area: agents
  can: Hand a selected span or a lane from the timeline to the prompt of an agent.
  reach: [window]
  words: [ask about this, drag]
---

- The strip is a row at the bottom edge of the tile, under the terminal, never over its text (AI-25). It takes at most
  0.6 of the height; more scrolls. It shows the oldest call that waits: the
  command in words, its effects, its device, its project, and until when; more calls are under a fold.
- All that the call sends can be read there: its first lines, the rest under a fold that scrolls (`sw_panels::whole`). A
  character that does not show is written as its number. Of a call too big to show whole, only Refuse is on.
- Approve, Grant for this session and Refuse are the Agents panel's own answers. For 0.5 s after a call appears they are
  asleep, so a click meant for the terminal approves nothing. The strip takes no key and never the focus.
- What a program prints cannot look like the strip: it is drawn outside the terminal's rows.
- A selection's menu on the timeline has Ask, with an entry per agent. It puts one line on the agent's
  prompt: `[sw:14 I2C1, 12.4 to 13.1 ms, 38 transfers]`, a link and what it is. When that is not in the agent's default
  project, the line names the project's number.
- A lane's menu and a drag of a lane or a selected span onto the tile do the same; the tile's edge lights while it is
  over it.
- The line is at most 256 bytes, without control characters or others that do not show, pasted in brackets. While the program does not ask for
  such pastes, as at a menu of its own, the line is refused with the reason. The app never presses Enter.
- Missing: a decoder's lane cannot be handed over, as no link leads to it (AI-28). Asking says so.
