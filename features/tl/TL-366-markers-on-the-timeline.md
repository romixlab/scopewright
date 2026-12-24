---
id: TL-366
title: Markers on the timeline
status: done
summary: The project's markers show in a lane, on the ruler and in the overview, with kind, name and author; a click goes there.
code:
  - crates/ui/sw_timeline_ui/src/marks/mod.rs
  - crates/ui/sw_timeline_ui/src/marks/lane.rs
  - crates/ui/sw_timeline_ui/src/marks/look.rs
  - crates/domain/sw_session/src/items/marks.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/marks.rs
  - crates/domain/sw_session/src/items/tests.rs
media:
  - crates/ui/sw_timeline_ui/tests/snapshots/markers.png
related: [AI-5]
---

- Every marker put with `view.mark` shows at once in each open timeline, in an untitled, a saved and a reopened project.
- The Markers lane stands under the ruler while the project holds a marker. A chip has the marker's shape, its author's
  icon (a robot is an agent), its kind in words, its name and its author. Its tooltip adds the time and the track.
- A kind has a shape of its own: a disc is a Note, a pennant a Flag, a ribbon a Bookmark, a triangle an Issue.
  Red is for an Issue alone; a Flag is amber, a Note and a Bookmark have the text's neutral colours.
- A marker on a time draws a line over all lanes; one on a track, a stretch or an item draws on that track's lane alone.
- Markers without room for a chip or a shape each stand as one with their count, whose tooltip lists them. A click on it
  zooms until they part; a click on a single one puts the playhead on it.
- Markers are put by command only. The window has no control for it yet (P2482#24dec-2053).
