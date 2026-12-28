# sw_derived

Tables made from a span of a recorded track (DATA-7): its events, its samples, a histogram or a spectrum.

- `check` says at once what cannot be made of a track, before any row is read.
- `derive` makes the table as a job and names its source in the run of the table.
- `again` names what makes a table once more, and `span_now` where its span lies in the session.

The rows are those `sw_export` writes for the track, so a table holds what a file would.

Layer `domain`. `sw_commands` checks who may call, and on which project, before it calls this crate.
