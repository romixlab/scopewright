# sw_chart_ui

The chart tile: one tile for every kind of chart of recorded tracks.

Layer `ui`. `sw_chart_tracks` reads the tracks and computes the chart on the session's pool for blocking work;
`ve_chart_ui` draws it. The tile saves what it shows as the JSON document of `sw_chart_tracks::Spec`. Linked, it follows
a span selected on the timeline, a click on a mark selects its item there, and the marks of selected items are ringed.

An empty tile offers the lanes that have a chart and asks for a Touchstone file; `use_picker` answers for the person in a test.
