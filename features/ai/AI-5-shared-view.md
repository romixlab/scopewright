---
id: AI-5
title: Shared view
status: wip
summary: Selection, cursors and visible range belong to the session, so an agent sees what the person sees and can point at items.
code:
  - crates/domain/sw_session/src/view.rs
  - crates/ui/sw_timeline_ui/src/cursor.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/view.rs
  - crates/ui/sw_timeline_ui/tests/it/cursor.rs
related: [PLAT-8]
---

- Done: the view and the presence of actors (`sw_session/src/view.rs`). An agent points at any time but moves the
  view only while the person follows it.
- Done: `view.follow` switches that, for a person alone, and the presence tells who is followed. `view.mark` puts a
  marker in the project (PLAT-8). Tests: `sw_commands_tests/tests/it/view.rs` and `edits.rs`.
- Done: where the timeline's cursor rests is the view's playhead (`sw_timeline_ui/src/cursor.rs`), so File, Import
  places a file at it. Test: `sw_timeline_ui/tests/it/cursor.rs`.
- Missing: the rest of the view in the timeline, and a switch to follow there.
