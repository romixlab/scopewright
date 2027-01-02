---
id: SHR-1
title: Share a project by a link
status: wip
summary: A link lets others look at a saved project from another PC; the person answers each newcomer and ends guests and links.
code:
  - crates/contracts/sw_share_api/src/lib.rs
  - crates/contracts/sw_share_guest_api/src/lib.rs
  - crates/faces/sw_share/src
  - crates/commands/sw_commands/src/share.rs
  - crates/foundation/sw_settings/src/share.rs
  - crates/ui/sw_share_ui/src
  - crates/product/scopewright/src/sharing.rs
tests:
  - crates/faces/sw_share/tests/it
  - crates/tests/sw_commands_tests/tests/it/share.rs
  - crates/ui/sw_share_ui/tests/it
  - crates/product/scopewright/tests/it/sharing.rs
agents:
  inside: the person alone makes a link, reads it, answers a newcomer and ends a guest; an agent is refused all of it
---

- File, Share by a link… opens the Share panel. A link is made for the saved project in front. It gives the whole project
  file with its `.files` folder and the track folders in it, never other files; projects it refers to are not shared.
- The app serves the link itself, over iroh (`ww_iroh`). Nothing is uploaded, and the link works while the app runs. A
  guest reads through `sw_share_guest_api` alone: say a name, list the files, read ranges of them, tell where it looks (SHR-3).
- Each newcomer is asked about, and the switch for it is always on for a whole project file. The name is what guests call
  themselves; the start of their key stands beside it.
- A link lives 1 h, 4 h, 24 h, any time set in `share.life`, or until it is ended. It ends with its project and the app
  unless it is kept; a kept one lies in a file only the person's user reads.
- End cuts a guest, a link or all at once. A wrong, an ended and an expired link give the same answer, `refused`, while the
  app runs.
- The `[share]` settings hold the limits: guests, questions, unproven connections and their time, requests, ranges and bytes
  at once, the upload for all guests, the length of a name. A section with an unknown value shares nothing.
- The relay is a setting: the public ones of the iroh project, one of your own, or none. The panel says what a relay sees.
- The secret of a link is told by Copy link alone. Its type prints blanked, and no list, act, log or notice holds it.
- Who looks, and where, shows on the timeline (SHR-3).
- Missing: the ticked tracks, a line for each guest on the Who track, the view as guests see it.
