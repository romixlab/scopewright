---
id: TL-383
title: Any field to any view, by drag
status: wip
summary: A field is dragged by its name onto a lane, past the last lane or onto an axis; menus and commands do the same.
related: [TL-262, TL-381, TL-382, AI-1, DEV-43]
code:
  - crates/contracts/sw_api_types/src/field.rs
  - crates/contracts/sw_session_api/src/fields.rs
  - crates/contracts/sw_items/src/field_view.rs
  - crates/domain/sw_session/src/field_views.rs
  - crates/domain/sw_commands/src/session/fields.rs
  - crates/domain/sw_lane_split/src/field.rs
  - crates/ui/sw_fields_ui/src/lib.rs
  - crates/ui/sw_fields_ui/src/item.rs
  - crates/ui/sw_fields_ui/src/recorded.rs
  - crates/ui/sw_field_views_ui/src/split/fields
  - crates/ui/sw_timeline_ui/src/table_heads.rs
  - crates/ui/sw_timeline_ui/src/xy_axes.rs
  - crates/ui/sw_field_views_ui/src/xy_fields.rs
  - crates/ui/sw_inspector_ui/src/fields.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/fields.rs
  - crates/ui/sw_timeline_ui/tests/it/field_drag.rs
  - crates/ui/sw_tree_ui/tests/it/fields.rs
  - crates/product/scopewright/tests/it/at_playhead.rs
agents:
  area: views
  can: Put a field of an item, a device or a table onto a lane, a new lane or an axis.
  reach: [session.fields]
  words: [drag, column, field, axis]
---

Written, not yet compiled or run. A field of a source is a track with a path in its items, or a table with a column
(`FieldRef`). Showing one needs no decoder and makes no new track.

Dragged from, each with the same in a menu unless said otherwise:

- A row of the Inspector's list "At the playhead". A track with several fields folds them out, a line each.
- The name of a field in a pinned card of the timeline.
- The head of a column of an event table; the button Fields over the table has the menu. Over its own table a head still
  moves the column.
- The head of a column of a data table: onto an axis of the plot of its table, as before.
- The label of a stream or an observed property in the tree of a device, and a small lane of a panel, which has no such menu.
  Both stand for the track the value is recorded on. Before it is recorded, the lanes and axes say so under the pointer.

Dropped on:

- A lane of numbers, when the unit is the same. Over a lane that fields were put into, it joins them, at most 8. Over a
  graph that the timeline draws by itself, both go into a new lane and the graph stays.
- The room past the last lane, or the lower edge where lanes fill the timeline: a new lane. A state or a text shows as
  bands.
- An axis of an XY view: the left edge is Y, the lower edge X. A button over the view names the field and gives the axis
  its channel back.

- A panel of the project whose parts are unlocked takes an item of a device, recorded or not, as a new part (DEV-43).

While a field is dragged, the places that take it light up. Over one that does not, a tooltip says why.

Each drop is one command of `session.fields` and one step of undo. The project keeps the lanes and axes as items, so
every timeline of the project shows them. A new target joins by one call, `sw_fields_ui::offer`, with a `Put` of its
own.

Missing:

- A board as a target.
- The card that follows the pointer closes when the pointer leaves the item: pin it with P to drag from it.
- A field over the samples of a series, and a series in a lane of fields: only an axis takes samples.
- A column of a data table on the timeline or an XY view: it has no time.
- Fields of a track on another clock than the session's, of a compared project or of one run alone.
- An XY view does not export its data while an axis shows a field.
