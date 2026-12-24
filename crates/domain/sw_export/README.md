# sw_export

The session's data as tables that files of other programs are written from (FILE-15).

Layer `domain`, builds for wasm32. The generic half is eventfull's: `eventfull_export_host` gives a module of formats the
data and writes a file whole or not at all, `eventfull_export_module` and the format crates make the module. This crate holds what Scopewright adds:

- `formats`: the formats files are written in. A new writer crate is one line there.
- `settings`: the settings of the program, the project and one export, laid over each other.
- `open`: the source of what a command names, such as the spectrum of a span.
- `preview` and `text`: a look at an export before it is written, and its text for the clipboard.

A new kind of export is a variant of `sw_session_api::ExportWhat`, a source in a module of its own and an arm in `open`
and `offers`.
