---
id: TL-377
title: Place and change a marker by hand
status: done
summary: A person places a marker from a menu or by a key, names it in place, and renames, re-kinds or removes any marker.
code:
  - crates/ui/sw_timeline_ui/src/marks/edit.rs
  - crates/ui/sw_timeline_ui/src/marks/aim.rs
  - crates/ui/sw_timeline_ui/src/marks/menu.rs
  - crates/ui/sw_timeline_ui/src/marks/calls.rs
  - crates/ui/sw_timeline_ui/src/marks/key.rs
  - crates/foundation/sw_settings/src/marker_key.rs
  - crates/contracts/sw_session_api/src/threads.rs
  - crates/domain/sw_session/src/items/mod.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/marks_by_hand.rs
  - crates/domain/sw_session/src/items/tests.rs
  - crates/tests/sw_commands_tests/tests/it/edits.rs
related: [TL-366, AI-5]
agents:
  area: views
  can: Rename markers, change their kind or delete them.
  reach: [session.threads.edit_items, session.threads.set_marker_kind, session.threads.delete_items]
  words: [bookmark, flag]
---

- `session.threads.set_marker_kind` changes a marker's kind and keeps its name, place and author. A comment is refused.
- The entry "Marker (M)" stands in the selection's menu and in a lane's menu, and the key M does the same. Both call
  `view.mark`.
- The key marks the selection, else the item under the pointer, else the cursor's time. A lane's menu marks the item
  clicked first. Without a cursor the time under the pointer is taken. Items apart are no one place: the entry is off and
  says so.
- The editor is a strip at the marker's time under the ruler, no window: four kinds with their shapes, the name, and
  buttons to set and to leave. Up and Down in the name step through the kinds. Enter sets it, Esc leaves. A name the
  session refuses stays in the field with the reason.
- A right click on a marker's chip, or on its shape on the ruler or in the overview, opens its own menu: Rename, the four
  kinds and Remove. Several drawn as one list each marker with that menu.
- Placing, a rename, another kind and a removal are each one entry of the project: one undo takes each back.
- The setting `timeline.marker_key` names the key: a letter, alone or with Shift or Alt. A, C, J, K, L, N and P are the
  timeline's own and are refused. The menus show the key set.
- An item that came late to its lane takes a marker as the others do. Among several drawn as one, or items selected in a row with
  it, the marker covers their time on the lane. Missing: on a lane that joins several recordings, which item is meant.
