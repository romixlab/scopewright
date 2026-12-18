# sw_session_ui

The Sources tree, the record controls and the session tabs.

Layer `ui`. `SourcesPanel` draws the Sources tool of the left panel: Record and Stop on top, then each device of the
session by role with its sources as check boxes. Record sends `capture.record` with the sources ticked and Stop
sends `capture.stop`, through the gate as the person at the window. The tab reads `session.sources.list` and
`capture.state` again when `session.history.changes` tells of a change in them.
