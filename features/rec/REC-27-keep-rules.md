---
id: REC-27
title: Keep rules for long recordings
status: wip
summary: A rule of a track holds its newest minute or size and keeps all of it around errors a decoder found; the rest goes.
code:
  - crates/contracts/sw_session_api/src/keep_rules.rs
  - crates/contracts/sw_items/src/keep_rule.rs
  - crates/domain/sw_capture/src/keep.rs
  - crates/domain/sw_capture/src/finish.rs
  - crates/domain/sw_decode/src/keeping.rs
  - crates/domain/sw_attach/src/decoding/keeping.rs
  - crates/domain/sw_session/src/keep_rules.rs
  - crates/commands/sw_commands/src/session/keep_rules.rs
  - crates/commands/sw_commands/src/session/keep_rules
  - crates/commands/sw_commands/src/keep_told.rs
  - crates/commands/sw_commands/src/finishing.rs
  - crates/commands/sw_commands/src/joining.rs
  - crates/ui/sw_keep_rules_ui/src
  - crates/ui/sw_session_ui/src/keep/full.rs
  - crates/product/scopewright/src/keep_now.rs
tests:
  - crates/domain/sw_capture/tests/it/keep.rs
  - crates/tests/sw_commands_tests/tests/it/keep_rules.rs
  - crates/tests/sw_commands_tests/tests/it/keep_full_disk.rs
  - crates/ui/sw_timeline_ui/tests/it/keep_rules.rs
  - crates/product/scopewright/tests/it/keep_now.rs
  - crates/product/scopewright/tests/it/quit_full_disk.rs
related: [REC-25, DEC-11, TL-366]
agents:
  area: record
  can: Hold only the newest part of a recorded track, and all of it around errors or other items.
  reach: [session.keep_rules, session.project.give_up_unwritten]
  lacks: What went is only an overview on the lane, which no command reads.
  words: [ring buffer, retention, drop, memory]
---

"Keep rule..." in a lane's menu sets how much of a recorded track is held. Without a rule all of it stays: the rule is the
permission to let go of data.

- The newest part always stays: a time, a size, or the one of both that is reached first.
- Older data stays around items: errors, warnings, items of a kind such as `0x50`, or markers set while it records. Each has
  its own time before and after, an hour at most. Items are those of every decoder that reads the track, or of one.
- An error is what a decoder attached to the track marks as one. The dialog names these decoders. Without one it says that
  nothing yields errors yet, and the rule can be set all the same.
- A piece goes only once every decoder attached to the track has read it. A decoder attached to the output of another counts
  too. A decoder that is paused or detached holds nothing.
- Tracks that decoders and analyses make stay whole, and take no rule.

Four settings belong to the rule:

- A decoder that hangs or failed: its data waits up to 64 MiB. Then the oldest goes unread and a notice says so, or the
  recording stops.
- The kept parts are full, at 256 MiB at first: the first ones stay, or the newest.
- A thin overview of what went, on at first: for each stretch the count of its items, or the lowest and the highest value. The
  lane draws it and says that only the overview is left. It is no data: no read, decoder or export gives it.
- What is on the disk. The dialog says it in plain words, with the most room that the track takes.

On the disk:

- A project in memory writes nothing by itself. In a project file, "The kept parts, while recording to disk", the choice at
  first, writes only these. The newest data is in RAM until the recording is saved or closed, and a crash before that loses it.
- "The newest data too" writes it as it is recorded, and deletes what the rule lets go of. `writes_window` of
  `session.keep_rules.list` and the card of the head tell which one it is.
- "Nothing" is for a project in memory. In a file it is off, and the command refuses it. A rule that said so before the project
  was saved has no effect there: the head says `no effect`, and all of the track stays.
- The room has a limit once the rule has a size: that size, what may wait, what may be kept and the pieces on their way out. By
  a time alone it is what the track records in that time.
- Only a Scopewright that knows of keep rules opens a file recorded under one. The dialog says it, and an older one refuses the
  file as a project of a newer Scopewright (PLAT-8).
- A project shared by a link gives the guests the files of such a track, and tells which ones went (SHR-1).

When the disk has no room for the newest data at the end of a recording:

- The save, the close or the quit fails with `DiskFull`, which names the bytes in RAM only and the room missing. Nothing is
  lost, the project stays open and the same step goes on once there is room. `unwritten` of `session.project.storage` tells how
  far a write got, and the bottom bar shows it.
- The dialog of a close or a quit then offers Try again, Cancel, and to close and lose the amount it names, after a second
  click. An agent or a script gets the error alone: `session.project.give_up_unwritten` is for the person.
- What was given up is a hole that says that the disk refused it. A shutdown, where nobody can be asked, ends the same way.
- "Save elsewhere" is off: a project whose data waits cannot move to another disk yet.
- A project saved from RAM goes on in its file, which is opened for that. If it does not open after three tries, the session shows
  it open to read, or goes on untitled when it does not open at all. The save says so, and nothing is recorded into nowhere.

How it shows:

- While the rule is at work, the head of the lane tells the newest part, how many stretches are kept and how much room they take.
  A warning colours it. Its card tells which decoder holds data back, and a click keeps what just happened.
- While it is not, the head says `next time`, `no effect` or `stopped`, and a click opens the dialog.
- Each kept stretch is a thin bar at the edge of the lane. Its card says who asked for it and why. A click goes to the error, a
  right click opens a menu that lets it go. A fine line shows where the newest part ends.
- What went draws as a hole of the lane, which says that the rule let it go and why.

Keeping by hand:

- Shift+K or "Keep what just happened" in the command palette keeps all that the newest parts hold now. The key does nothing
  while text is typed or a terminal has the keyboard.
- "Keep the selection" in the palette, or "Keep it" in the menu of the selection, keeps the selected time of the selected tracks
  under a rule.
- Ctrl+Z takes back what the person kept or let go, in the menus on the lane too, each track of a selection by itself.

Limits:

- A project that moved from memory to a file while it recorded, by itself as memory ran short or by a save, lets go of nothing:
  the head says `no effect`. Saved again once nothing is recorded or computed, it goes on in the file and the rule works.
- A rule begins with a recording. One set while the track records begins with the next, unless that recording began under a
  rule. Changing or clearing it takes effect at once.
- Values that hold until the next, such as levels and states, take no rule.

`session.keep_rules.set` has the effect `destructive`, as what goes does not come back: an undo only ends the rule. `clear` and
`keep` are edits, `list` reads. `keep` holds a stretch by hand and tells how much of it is gone already. `keep_recent` holds all
that the newest parts have now. `kept` lists the kept stretches of a track with what asked for them. `let_go` is `destructive`: it
lets one go, and an undo holds again only what did not go by then. The rules are saved with the project.
