---
id: SCR-14
title: Side by side with the Rerun viewer
status: done
summary: Two example programs send tracks of a project to the Rerun viewer and move the playheads of both together.
code: [examples/rerun_bridge.py, examples/to_rerun.py]
related: [SCR-3, SCR-11, AI-5, AI-12, FILE-13]
agents:
  area: scripts
  can: Show tracks of a project in the Rerun viewer and move both playheads together.
  reach: [uv run examples/to_rerun.py, uv run examples/rerun_bridge.py]
  lacks: Both programs lie in the source repository, not in the app.
  words: [3D, robot, ROS]
---

The Rerun viewer shows 3D scenes and robot models. Two programs put it beside Scopewright at the same moment. Neither
is part of the app or of the package `scopewright`: each names what it needs in its own header, and `uv run` fetches
it.

- `to_rerun.py` reads a project with the package (SCR-11) and sends chosen tracks: numbers, states, logs, and a
  quaternion as the rotation of axes. All go on one timeline of dates, so the runs lie as in Scopewright (FILE-13). A
  run without a date is refused until one is given.
- `rerun_bridge.py` joins the playhead of an open project with the time of the desktop viewer, exact to the nanosecond
  and at most 30 changes a second. It ends with Ctrl+C or with either program.
- Scopewright takes a time from the bridge only while the person follows it (AI-5). Until then the viewer follows
  Scopewright, not the other way, and the bridge says so.
- While Scopewright plays, its playhead reaches programs only once it rests. The viewer jumps there then.
- The bridge uses the socket for agents (AI-12), as the Python client of SCR-3 is not built.
- The viewer in a browser takes no commands from another program, so the bridge works with the desktop viewer alone.

No automated test: both were tried by hand with Rerun 0.47 without a window. Rerun calls the interface for its time
unstable, so the examples name the version.
