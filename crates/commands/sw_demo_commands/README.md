# sw_demo_commands

The demos of the command API: the project `session.demo` fills, its pretend dongle, a script tried on one, and the stage a
start page plays on.

Layer `commands`, builds for wasm32, no egui. All of it works over a `DemoHost`, the trait through which it reaches the app
that serves it. `sw_commands` implements that trait and calls this crate behind its gate.

- `open`: `session.demo`, the scenes of the start page as an untitled project (PLAT-60). `fill` has a script write their
  data, `parts` runs it once for each scene side by side, `steps` starts the analyses and opens the views.
- `arm`: the other demo, the robot arm that loses a step (PLAT-87).
- `reset`: `session.reset_demo`, the shipped scripts brought back (SCR-13).
- `dongle`: the pretend dongle of the demo and its clock (PLAT-10).
- `data`: the example data of the Data page (DATA-1).
- `tried`: a script run on a pretend dongle, in an app of its own in memory (SCR-1).
- `stage`: a start page played on another such app, with its tiles and its limits (SCR-13).
- `host`: what all of them need of the app and its sessions.

A script runs here without a click, so each of its calls passes a closed list first: `fill`, `tried` and `stage` have one
each. The tests of those gates need a whole app. They lie in `sw_commands` and reach the gates through the feature
`test-support`.
