# sw_scripts

The `scripts` area of the command API: the scripts of each open project, their checks and their runs. `sw_script` holds
the texts, the checks and the runs themselves; this crate ties them to the sessions, their projects and their callers.

It also keeps what the person typed into a script and did not save, what is known of scripts on this PC, and what a
script left on when its project closed.

Layer `commands`, builds for wasm32. It reaches the app through `ScriptHost` and a session through `ScriptedSession`.
`sw_commands` implements both.
