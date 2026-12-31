# sw_address

The link to a place in a recording, as text that can be sent, kept in a note and opened later:

```text
scopewright:place?v=1&project=0f1e…&name=Boot%20trace&track=I2C1&track-id=…&clock=…&at=12.4..13.1&view=12..14
```

`Place` holds what such a link names: the project by id and name, a track by name and id, a time or a range on the track's own clock, what the view shows around it, one item, a layout by name, and the project's path on the PC that made the link. Only the project's id is required. `Place::text` writes the link and `read` reads one.

A link comes from anyone. `read` limits its length and that of each text, and refuses characters that are not seen. What it does not know, or cannot read, becomes a `Note` for the person; the rest of the link is used. So an older version opens the link of a newer one.

`check_path` says whether the path in a link may be opened at all: only a whole path of a project file on this PC, never a network path, a device or a pipe. It looks at the text alone and touches no disk. This crate opens nothing.

The crate is `no_std` with `alloc` and builds for wasm32.
