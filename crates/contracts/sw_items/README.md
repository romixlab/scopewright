# sw_items

Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register accesses,
decoded fields, acts on the Who track, the I2C transactions the app sent.

Layer `contracts`, `no_std`. Every type here is stored in tapes, so the crate is on a stable wire line, now `w1.26`
(`wire` in `[package.metadata.wire_weaver]`). It names no type of a design-line crate. Written so far:

- `act`, the item type of the Who track (AI-8): one act as a span, one track per actor. The command API's `ActView`
  stays on the design line; the session converts between the two.
- `check_source`, a user item of the project, child of a check (SCR-13): the steps that make the lane it reads.
- `derived_table`, the application item of a table's run (DATA-7): the span of a track it was made from, and how.
- `project_script`, the value at `scripts/<name>` of a project (SCR-1): a script's number, use, revision and text.
- `project_setting`, the value at `settings/<key>` of a project (DATA-11): a setting it brings with it, as TOML.
- `track_filter`, a user item of the project per track that has one (TL-380): the filter that dims the rest of its lane.
- `burst_group`, a span item of a lane of grouped bursts (TL-388): a burst's sizes, its decay, its ring and its group.
- `keep_rule`, a user item of the project per track that has one (REC-27): how much of the track is held, and around what more.
- `track_look`, a user item of the project per track that has one (SCR-12): the script that shows the items of the track.
- `attached_decoder`, a user item of the project per decoder attached (DEC-12): the decoder, its settings and what it reads.
- `field_view`, user items of the project (TL-383): a lane that draws fields of tracks, and a field on an axis of an XY view.
- `row_name`, a user item of the project per row of a digital lane that was named (LA-4): the track, its channel and the name.
- `script_entry`, a user item of the project (SCR-13): the script that play starts at the item's place.
- `table_source`, the application item of a table's run (DATA-1): the name of the file it was read from.
- `wave`, span items and instants of the signals of a simulation (FILE-38): nine levels, a real number, a text, and the
  list of scopes a reader gives.
- `tape`, a user item of the project per tape (PLAT-8): its run, name and span.

`schema/unreleased.json` describes each item type; a change of a type edits it by hand. A release numbers it
(`just release-files`): `VERSION` + 1 and `schema/v{VERSION}.json`. `api_snapshots/` holds the API snapshot of each
release; the evolution test (`tests/it`) checks the source against it. A change that breaks a stored type raises
`wire`; a new field or variant carries `#[since]`. `just release-files` also saves the release's API snapshot.
