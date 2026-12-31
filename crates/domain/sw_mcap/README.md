# sw_mcap

MCAP files (FILE-27 and FILE-28): an open container of messages, each with a time and a schema, that Foxglove, Rerun and
the tools of ROS 2 open.

- `container` writes and reads the container itself, from the specification at <https://mcap.dev/spec>.
- `McapFormat` is the export: the rows of a track, samples, CAN frames and levels as protobuf messages.
- `add` puts the reader into a module of file readers: numbers become graphs, texts and named values states.

Layer `domain`. A file is untrusted: each count and length has a limit, a damaged or cut file is read as far as it goes,
and what is not read is told with the reason. The fuzz target `mcap` runs over the reader and its corpus replays in the
tests.

## Why it is so

- Messages are written in protobuf, their descriptor in the file. Foxglove plots the fields and Rerun reads them by
  reflection; Rerun shows JSON messages as bytes alone. A log line is a `foxglove.Log`, which both show as a log.
- Foxglove publishes no schema for a plain number, a CAN frame or a network packet, so those have messages of their own in
  the package `scopewright`. The unit of a field stands in the metadata of its channel as `unit.<field>`.
- The container is written here, as the `mcap` crate compresses by C libraries. Chunks are compressed by `lz4_flex` and
  read by it or `ruzstd`, both in Rust.
