---
id: SCR-3
title: Python and Rust clients
status: wip
summary: A Python package and a Rust crate drive a running Scopewright over one connection that stays open.
related: [AI-1, AI-6, AI-12, AI-27, SCR-1, SCR-11]
code:
  - crates/faces/sw_serve/src/api_socket.rs
  - crates/faces/sw_serve/src/api_server.rs
  - crates/faces/sw_serve/src/api_devices.rs
  - crates/commands/sw_commands/src/programs.rs
  - crates/foundation/sw_client
  - crates/domain/sw_own_tracks/src/lib.rs
  - crates/faces/sw_py/src/live.rs
  - crates/faces/sw_py/src/quantity.rs
  - crates/faces/sw_py/python/scopewright/_live.py
tests:
  - crates/faces/sw_serve/tests/it/programs.rs
  - crates/domain/sw_own_tracks/tests/it/main.rs
  - crates/faces/sw_py/tests/test_live.py
agents:
  area: scripts
  can: Put values of a running Python or Rust program on the timeline of the open app.
  reach: [capture.create_tracks, capture.append, capture.append_samples, capture.append_levels, capture.append_frames, session.now]
  lacks: The Python package sends no commands to the app or its devices.
  words: [sw.live, own tracks, logging]
---

A program opens one connection to `api_N.sock` of a window, keeps it, and makes many calls and streams on it. The Rust client
is `sw_client`: `connect` finds the window and answers with the command API as the app's panels call it.

- The socket lies beside the one of MCP (AI-12) with the same guards: this user of this PC only, 32 programs at once. The
  setting `mcp.socket` turns both off.
- A program with the token of a tile (AI-27) is that tile's agent. Any other is an actor of its own that asks the person as an
  agent does and never counts as one. The token guards against mistakes: a program may leave it out.
- The window is the one named, the tile's, or the one that had the focus last. A named project must be open there.
- A program whose wire version does not fit is refused with the versions of both sides.
- A closed window ends every call and stream; the program connects again itself.
- A request to a device names the API it was built for. One for another API is refused. One that names none is refused where
  the device's API has a hash, with a text that says to build the program with a newer wire_weaver.
- Devices answer calls, reads and writes. Their streams, sinks and observed values are refused; recorded ones are read as
  live tracks.

Values of a program on the timeline:

- `sw.live("supply test")` in Python, `sw_own_tracks` in Rust. Each name is a track: numbers with or without a unit, states,
  lines, arrays at a rate or with times, structs as a group, and Python's logging.
- The first value fixes the unit of a name; later ones convert or are refused. A time is now or given.
- `sw.live` never waits: values the app does not take are dropped and counted, and the track says how many are missing.
- `sw.record` waits for the app up to a limit, then fails, and never loses a value in silence.
- Both connect again by themselves, and a line says how long the app was away. The end of a program sends the rest within a limit.
- Tracks of its own need no question beyond the person's policy for edits. The program is an actor under its name, as others are.
- `session.now` tells the session's time, which a program matches its own clock with.

Not built yet: devices, commands and reads of the running app from Python, with stubs made from the `ApiBundle`. The package is not on
PyPI. Named pipes on Windows are not tested. A program has the rights of who started it (SCR-1).
