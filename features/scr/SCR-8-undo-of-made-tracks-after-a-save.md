---
id: SCR-8
title: Undo of made tracks after a save
status: done
summary: Tracks that a script or an agent made can be undone after the project was saved.
code:
  - crates/domain/sw_session/src/making.rs
  - crates/domain/sw_session/src/off.rs
  - crates/domain/sw_entries/src/told.rs
tests:
  - crates/domain/sw_session/src/making/tests.rs
  - crates/tests/sw_commands_tests/tests/it/made/undo.rs
  - crates/tests/sw_commands_tests/tests/it/undo_saved.rs
related: [SCR-1, FILE-2, TL-7]
agents:
  inside: undo of made tracks works after a save as before it
---

Every step can be undone after a save, also after one under another name and in a project opened again.

- Made tracks are shown as an imported file is (FILE-2): their run is written withheld, and one `ShowPuts` entry of the actor
  shows it. That entry touches no item, so no save stands in the way of its undo.
- The app alone puts the tape's item. It lists the runs that an undo took off the timeline too, so a redo finds them in a
  project opened again.
- An undo while the tracks are still filled ends them at their last item. A redo brings them back finished.
- Taking back all changes of one actor covers the tracks: by its undo step by step, or by `session.history.revert` of each entry.
- Changes discarded at a close drop the tracks made since the last save for good.
- A project of an older version opens as before. There the tracks' entry put the tape's item, so an undo of it after a save is
  still refused, and the refusal names the change in the way.
- Nothing new is stored: older versions read these projects.
