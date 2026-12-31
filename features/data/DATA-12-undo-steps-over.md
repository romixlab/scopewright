---
id: DATA-12
title: What undo steps over
status: wip
summary: Undo and Redo name the change they are about, and step over the kinds of changes that the person chose.
related: [DATA-11]
agents:
  area: project
  can: Undo and redo your own changes, or revert one change of anybody.
  reach: [session.history.undo, session.history.redo, session.history.revert]
  words: [take back, step back]
---

Edit, Undo and Edit, Redo name the last change of the person in the project in front, with Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y.
A plot that is drawn on keeps these keys while it has the keyboard.

- `undo.step_over` lists the kinds of changes that stay as they are: `settings`, `data`, `scripts`, `notes`, `timeline`. It is
  empty at first. The Settings window has the page Editing with a switch for each.
- It is the person's own setting: a project cannot set it, and the undo of an agent or a script steps over nothing but the steps of a file deleted for good (FILE-24).
- The tooltip of the entry names the newest changes stepped over and counts the older ones.
- Undo is refused when a later change of the same stands in the way. Nothing changes then, and the message names that change,
  its author and its time. An agent gets its entry as `ChangedSince`, which `session.history.revert` takes.
- Code: `sw_commands/src/undo_next.rs`, `sw_entries/src/told.rs`, `sw_data_ui/src/undo_words.rs`, `scopewright/src/undo.rs`.
