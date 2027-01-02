---
id: AI-5
title: Shared view
status: wip
summary: Selection, cursors and visible range belong to the session, so an agent sees what the person sees and can point at items.
code:
  - crates/domain/sw_session/src/view.rs
  - crates/domain/sw_session/src/view/follow.rs
  - crates/domain/sw_session/src/view/led.rs
  - crates/ui/sw_actors_ui/src/actors.rs
  - crates/ui/sw_timeline_ui/src/cursor.rs
  - crates/ui/sw_timeline_ui/src/lead.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/view.rs
  - crates/ui/sw_actors_ui/tests/it/lead.rs
  - crates/ui/sw_timeline_ui/tests/it/cursor.rs
  - crates/ui/sw_timeline_ui/tests/it/lead.rs
  - crates/ui/sw_timeline_ui/tests/it/shown.rs
related: [PLAT-8]
agents:
  area: views
  can: Read what the person selected and sees, select or point at a place for them, and set cursors.
  reach: [view.get, view.point, view.presence, view.select, view.set_cursor, view.following]
  lacks: An agent moves the view only while the person follows it.
  words: [cursor, playhead, follow]
---

- Done: the view and the presence of actors (`sw_session/src/view.rs`). An agent points at any time but moves the
  view only while the person follows it.
- Done: `view.follow` switches that, for a person alone, and the presence tells who is followed. `view.mark` puts a
  marker in the project (PLAT-8). Tests: `sw_commands_tests/tests/it/view.rs` and `edits.rs`.
- Done: where the timeline's cursor rests is the view's playhead (`sw_timeline_ui/src/cursor.rs`), so File, Import
  places a file at it. Test: `sw_timeline_ui/tests/it/cursor.rs`.
- Done: "Follow" in the row of each agent and program under Edit, Agents (`sw_actors_ui/src/actors.rs`) lets it move
  the playhead and the view of the project shown. Off at first, one at a time, never saved, and refused to anyone but
  the person. It ends when the connection closes. Test: `sw_actors_ui/tests/it/lead.rs`.
- Done: the timeline goes where the followed one puts the playhead and says over the lanes whom it follows, with
  "Stop following". A hand of the person on the playhead or the view pauses it until "Go on"
  (`sw_timeline_ui/src/lead.rs`). Moving a tile does not. Test: `sw_timeline_ui/tests/it/lead.rs`.
- A followed one may also select, play, choose the tracks heard and set the caption: they are parts of the view.
  Scripts that play starts keep the rules of SCR-13.
- Done: `view.show` and `view.glide` answer whether a timeline goes there (`sw_session/src/view/led.rs`): `Goes`, `NoTimeline`
  where none of the session is open, `OtherInFront` where another project is shown.
- Done: a timeline built anew, as the project is saved or another one opens or closes, goes on following in a window
  without the focus, and while it is hidden. The same range shown again brings back one that went on with a recording.
  Test: `sw_timeline_ui/tests/it/shown.rs`.
- Missing: `view.play`, `pause`, `play_stretch` and `jump_stretch` do not say when no timeline takes them.
- Missing: the rest of the view in the timeline.
