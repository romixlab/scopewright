# sw_export_programs

The export modules in use and the export programs of this PC (FILE-15): the folders they lie in, which the person
allowed, the start and end of one for an export.

Layer `domain`, builds for wasm32, where only the app's own module is in use. `ExportModules` holds the modules;
`use_programs` gives it the folders and what it needs of the process. Only the app's window allows a program, by a
`PersonsAct`; no command does. `closed` says whether a path lies in one of the folders, for the commands that take paths.

`sw_commands` serves `session.exports` over it. The tests that start a real program are there, as they need a session.
