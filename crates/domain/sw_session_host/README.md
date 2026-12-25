# sw_session_host

The process side of the open sessions: their clock and background work, which are open and bound to whom, which
records each stream, how fast each store fills.

Layer `domain`, builds for wasm32. `Clock` and `Tasks` are what a process gives its sessions; `SystemClock` and
`Threads` are the app's, on a page those of the browser. `Sessions` keeps the sessions open in the process, at most the caller's `max`, and
the session each connection is bound to (PLAT-8). `Recorders` lets one session at a time record a device stream and
names the one that holds it. `Fill` samples how much a session's store took in and forecasts when it reaches its
limit in RAM (PLAT-39).

`sw_commands` builds each area of the command API on this crate. It holds no command itself.
