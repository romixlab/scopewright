---
id: DATA-12
title: What undo steps over
status: wip
summary: Undo and Redo name the change they are about, step over the kinds the person chose, and a history lists every step.
related: [DATA-11]
agents:
  area: project
  can: Undo and redo your own changes, go back to a step of yours, list who changed what and when, or revert one change of anybody.
  reach: [session.history.undo, session.history.redo, session.history.revert, session.history.steps, session.history.go_to]
  words: [take back, step back, undo history, who changed]
---

Edit, Undo and Edit, Redo name the last change of the person in the project in front, with Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y.
A plot that is drawn on keeps these keys while it has the keyboard.

- `undo.step_over` lists the kinds of changes that stay as they are: `settings`, `data`, `scripts`, `notes`, `timeline`. It is
  empty at first. The Settings window has the page Editing with a switch for each.
- It is the person's own setting: a project cannot set it, and the undo of an agent or a script steps over nothing but the steps of a file deleted for good (FILE-24).
- The tooltip of the entry names the newest changes stepped over and counts the older ones.
- Undo is refused when a later change of the same stands in the way. Nothing changes then, and the message names that change,
  its author and its time. An agent gets its entry as `ChangedSince`, which `session.history.revert` takes.
- Edit, Undo history opens a window with every step of the project, the newest first: what it did, who made it and when. A
  click on a step of the person's own goes back or forward to it. Each step has a Revert for that change alone.
- A step that undo leaves is off and its tooltip says why: another made it, its kind is stepped over, its data was deleted for
  good, or no redo reaches it any more.
- `session.history.steps` gives the same list to an agent, and `session.history.go_to` undoes or redoes only the caller's own
  steps, one entry each. It stops where a later change stands in the way and names that change.
- What the app itself records is not in the list. A step from before a compact is listed only while the project holds its call.
- A project open to read only tells no history: the store gives its model only to a caller that may write.
- Code of the history: `sw_entries/src/steps.rs`, `sw_session/src/items/go_to.rs`, `sw_commands/src/session/history.rs`,
  `sw_data_ui/src/history.rs`.
- Code: `sw_commands/src/undo_next.rs`, `sw_entries/src/told.rs`, `sw_data_ui/src/undo_words.rs`, `scopewright/src/undo.rs`.
