---
id: SHR-3
title: See who looks at a shared project
status: testing
summary: The owner and the guests of a link see each other's pointer and selection with the name, and may follow each other's view.
code:
  - crates/contracts/sw_share_guest_api/src/lib.rs
  - crates/commands/sw_commands/src/onlookers.rs
  - crates/faces/sw_share/src/looks.rs
  - crates/faces/sw_share/src/company.rs
  - crates/ui/sw_timeline_ui/src/people.rs
  - crates/ui/sw_timeline_ui/src/people/cursors.rs
  - crates/ui/sw_panels/src/pictured.rs
  - crates/product/scopewright/src/sharing.rs
tests:
  - crates/faces/sw_share/tests/it/looks.rs
  - crates/ui/sw_share_ui/tests/it/main.rs
  - crates/product/scopewright/tests/it/sharing.rs
agents:
  inside: it is for the persons at the two ends; an agent or a script reads none of it, and no picture or film shows it
---

- While somebody looks over a link, a strip over the lanes names them. On the lanes a thin line with the name shows where each
  points, and an outline with the name what each selected. The colour is a second sign and never the only one.
- A line fades after 10 s without a word from its owner and is gone after 15 s. One who left or was ended goes at once.
- A click on a name moves the view with theirs. An own scroll or zoom, Esc or another click ends it. Without that click nothing
  that comes over a link moves, selects or changes anything.
- Who follows somebody tells no view of their own, so two who follow each other do not chase each other.
- "Show their cursors" hides them all, "Send mine" keeps the own one back: `share.show_cursors` and `share.send_cursor`.
- "Guests see each other" is a switch of each link, on for a new one. Off, a guest sees the owner alone.
- Each side sends the newest look alone, at most 20 in a second and nothing while nothing changes. The owner's app cuts what a
  guest sends past that, holds at most 32 lanes of a selection, and checks the names and the admission as for every call.
- Times cross the link as UTC, as the sessions at the two ends count from zeros of their own.
- Looks live in memory while the link does: they are not recorded, saved or undone. The lines and names are left out of a pass
  whose pixels go into a picture or a film.
