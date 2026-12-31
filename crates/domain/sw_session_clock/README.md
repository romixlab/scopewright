# sw_session_clock

The clocks of a project's sessions: each session's own, anchored to UTC, and where the runs of earlier sessions sit on
it (PLAT-19).

- `SessionClock`: a session's host clock, under a key of its own, and where its tick 0 is on UTC (`WALL_CLOCK`).
- `Placement`: the ticks to add to a tick of each clock of a project to place it on the session's clock.
- `RunPlace`: where one run sits on the session's clock.
- `place`: anchors a session in a store and places the runs there; `place_read` does so in a store opened to read.
- `HOST_CLOCK`: the clock of a project saved before each session had its own; its place is estimated
  (`is_estimated`).

Layer `domain`. `sw_capture` writes a session's runs on its clock.
