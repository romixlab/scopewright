# sw_export

The session's data as tables that files of other programs are written from (FILE-15).

Layer `domain`, builds for wasm32. The generic half, typed columns, formats and the job that writes a file whole or not
at all, is eventfull's `eventfull_export_core` and its format crates. This crate holds what Scopewright adds:

- `formats`: the formats files are written in. A new writer crate is one line there.
- `settings`: the settings of the program, the project and one export, laid over each other.
- `open`: the source of what a command names, such as the spectrum of a span.
- `preview` and `text`: a look at an export before it is written, and its text for the clipboard.

A new kind of export is a variant of `sw_session_api::ExportWhat`, a source in a module of its own and an arm in `open`
and `offers`.
