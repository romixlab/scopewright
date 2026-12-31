---
id: TL-368
title: Views of removed tracks
status: done
related: [TL-18, TL-19, TL-262, TL-291, SCR-1]
summary: An XY view, spectrum, table or histogram whose tracks left the project says so, offers Remove, and shows them again once they are back.
code:
  - crates/ui/sw_timeline_ui/src/kept.rs
  - crates/ui/sw_timeline_ui/src/linked.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/removed.rs
agents:
  inside: what a view shows once its track is gone
---

A tape removed, a result dropped or an undo takes tracks out of the project while a view of them stays open.

- Done: the view then draws nothing old. It says that its tracks were removed from the project, or computed anew, in the
  tile and on the tile's light, and offers Remove, which closes it (`sw_panels/src/closing.rs`).
- Done: once the tracks are back, such as by an undo or a redo, the view reads them again. A selection of other tracks
  that are still there shows those, in the XY view and the spectrum.
- Done: a run is gone when the store hides it or does not hold it, or when no lane draws it any more. The session's
  change feed wakes the view's own window, so a view popped out says it too; another run's data does not wake it.
