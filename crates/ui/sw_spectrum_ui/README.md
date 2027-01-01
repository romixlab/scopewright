# sw_spectrum_ui

The Spectrum view: the level of a series against frequency, averaged over the timeline's selection, or live.

Layer `ui`. `SpectrumWidget` is a widget of the layout. A layout saves it by that name, with the track it is bound to and its
look. It follows the selection through the view context of `sw_linked_ui` and never depends on the timeline. A lane's menu
opens it by its kind, `SPECTRUM_VIEW`, with `layouts.open_widget`.

The FFT, the tones and the lines are made on the session's pool for blocking work; `ve_chart_ui` draws them. Its tests are in
`sw_timeline_ui`, whose lanes they select on. The web build has no spectrum, so the crate is empty there.
