---
id: TL-364
title: Comment on an area of the window
status: done
summary: A comment on something away from the timeline names its time, and keeps the picture and what lay there.
code:
  - crates/ui/sw_areas_ui/src/comment/
  - crates/domain/sw_areas/src/comment.rs
  - crates/commands/sw_commands/src/threads_area.rs
  - crates/contracts/sw_items/src/area_note.rs
  - crates/product/sw_scene_ui/src/note_tiles.rs
tests:
  - crates/ui/sw_areas_ui/tests/it/comment.rs
  - crates/tests/sw_commands_tests/tests/it/threads_area.rs
  - crates/product/scopewright/tests/it/lasso.rs
agents:
  area: views
  can: Comment on an area drawn around anything in the window, with its picture.
  reach: [window]
  words: [lasso, screenshot]
---

- The composer proposes a time and says where it comes from: the drawing, the rows drawn around, the cursor, or the
  middle of what the timeline shows. The button carries it, "Comment at 12.480 s", and pressing it is the confirmation.
- The time shows as a pin on the ruler. After "Pick on the timeline" the next click on a ruler or a lane sets it.
- The comment has a child item, `sw_items::area_note::AreaNote`, with the picture as its attachment: it is deleted, undone
  and copied with the comment.
- The comment's card in the timeline shows the picture small and what lay there as text. A click on either brings the
  tile to the front; a closed one opens again from its kind and source. A pair of series opens on their first channels.
