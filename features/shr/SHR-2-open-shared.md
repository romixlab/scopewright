---
id: SHR-2
title: Look at a project of another PC by a link
status: wip
summary: File, Open link… opens a project shared from another PC to look at; new data comes in while it is recorded there.
code:
  - crates/faces/sw_share/src/join.rs
  - crates/faces/sw_share/src/road.rs
  - crates/commands/sw_commands/src/share.rs
  - crates/commands/sw_commands/src/opening.rs
  - crates/ui/sw_share_ui/src/ask.rs
  - crates/ui/sw_share_ui/src/joins.rs
  - crates/product/scopewright/src/links/ask.rs
tests:
  - crates/faces/sw_share/tests/it/joins.rs
  - crates/tests/sw_commands_tests/tests/it/share.rs
  - crates/ui/sw_share_ui/tests/it
  - crates/product/scopewright/tests/it/sharing.rs
agents:
  area: project
  can: Read a project of another PC that the person opened, as any other project that is only looked at.
  reach: [session.list, session.attach]
  lacks: Only the person opens such a link, and nothing in the project can be changed.
  words: [shared, link, remote, guest, join]
---

- The app asks before it connects to a pasted link, says what the other PC learns, and takes the name the owner and the other
  guests see.
- The project opens in a session of its own that is only looked at. It is read block by block through `RemoteStoreFiles` of
  eventfull and a private cache of at most `share.cache_max`, which goes with the link.
- A view asks for exactly the bytes it needs, many ranges in one request, within the limits the owner's PC says with its yes.
- Scripts, recipes, settings and the layout kept in such a project are not started or used: they came from another PC.
- A refusal says no reason, as the owner's PC gives none, and what to do: ask for a new link. After the owner ended it, what is
  on the screen stays until the person leaves.
- A shared link on the command line or from the system opens nothing: its secret has no place there.
- Missing: a page that shows a shared project in a browser.
