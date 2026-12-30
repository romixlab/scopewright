# sw_export

The session's data and the project's tables as files of other programs (FILE-15).

Layer `domain`, builds for wasm32. The formats belong to export modules, which speak the contract of eventfull's
`eventfull_export_api`. `eventfull_export_host` reads a source for them and writes their files whole or not at all. One
module is part of the app, from CSV and XLSX to Arrow and SigMF. This crate holds what Scopewright adds:

- `Modules`: the modules this app has, their formats and settings groups. A format is called `module/format`.
- `settings`: the settings of the modules, the program, the project and one export, laid over each other by group.
- `open`: the source of what a command names, such as the spectrum of a span, in the shape that tells most of it.
- `series/blocks`: the samples of a series as the store holds them, block by block, for raw IQ and SigMF (FILE-25).
- `raw`: the format of the samples alone in one file.
- `datasets`: a table of the project with its conditions and the recipe that made it, and what its steps found.
- `table`: any source as a table, for a format that takes only tables, a preview and the clipboard.
- `preview` and `text`: a look at an export before it is written, and its text for the clipboard.
- `ready`: every file an export writes, before the first is written.

A new kind of export is a variant of `sw_exports_api::ExportWhat` and a source in a module of its own. It has an arm in
`open` and in `offers`; a kind of a table has the second one in `table_offers`.
