---
id: AI-28
title: Links and places for agents
status: wip
summary: An agent links to a target as `sw:12`, opens views beside its own tile and brings an open one to the front.
code:
  - crates/domain/sw_commands/src/links.rs
  - crates/domain/sw_commands/src/places.rs
  - crates/ui/sw_agent_ui/src/links.rs
  - crates/product/scopewright/src/app/placing.rs
  - crates/product/scopewright/src/own_tabs.rs
  - crates/ui/sw_panels/src/opener.rs
tests:
  - crates/domain/sw_commands/tests/it/agents.rs
---

- `view.link(target, name)` gives `sw:N`; the same target keeps its number and takes the new name. At most `LINKS_MAX` per
  session. Numbers are never given twice and end with the session. A target the project has not is refused.
- `view.linked(N)` says where it leads and whether the target is gone; `view.show_link(N)` selects it, shows its time and
  its tracks, and opens its device's view for a source.
- In an agent tile `sw:N` is a chip with the link's name. The card says what it is, its time and its lane. The pointer
  over it lights the target, and a click shows it. A gone target's chip is grey and does nothing. The same for
  `scopewright:N` as a hyperlink of the terminal. `http` and `https` open the browser; no other scheme does anything.
- `layouts.open_widget` takes a place: beside, below, or a tab. An agent of a tile gets its own tile as the anchor, and
  beside when it names none; all others get a tab as before.
- `layouts.reveal(widget)` brings an open widget to the front of its page, tab and project, and never raises the window
  over another app. One that is not open is an error.
- Missing: the check of a target, `is_gone`, `show_link`, the chip's card, light and click, `reveal` in the app.
