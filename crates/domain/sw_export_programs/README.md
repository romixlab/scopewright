# sw_export_programs

The export modules in use (FILE-15): the app's own formats, and those of the programs the person allowed.

Layer `domain`, builds for wasm32, where only the app's own module is in use. `ExportModules` holds the modules. The
programs themselves belong to `sw_programs`, for every contract: their folders, the list of what the person allowed, the
looks and the starts. `ExportModules::programs` gives them; this crate reads their formats and starts one for an export.

`sw_commands` serves `session.exports` over it. The tests that start a real program are there, as they need a session.
