# sw_session_ui

The Sources tree, the record controls and the session tabs.

Layer `ui`. `SourcesPanel` draws the Sources tool, which the bottom bar's record button docks in the left panel:
Record and Stop on top, then each device of the session by role with its sources as check boxes. Record sends
`capture.record` with the sources ticked and Stop sends `capture.stop` for all, through the gate as the person at the
window. While a recording runs, a tick starts its source and an untick stops it alone. The tab reads `session.sources.list`, `capture.state` and
`capture.recorded` again when `session.history.changes` tells of a change in them.
