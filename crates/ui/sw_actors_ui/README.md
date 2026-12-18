# sw_actors_ui

The Agents panel: connected agents, their commands, pending approvals, grants and the stop button.

Layer `ui`. `AgentsPanel` is the panel, `AgentsWidget` puts it in the app's tiles, and `Waiting` tells the app's shell
which calls wait for the person. Every action is an `actors` command through the gate.
It reads the area when `session.history.changes` tells of a change in it, not on a timer.
