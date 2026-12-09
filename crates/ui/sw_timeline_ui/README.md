# sw_timeline_ui

The timeline panel: tracks of every source on one time axis, on eventfull's widgets.

Layer `ui`. `TimelinePanel` is a `ve_widget` widget that the open-widget menu offers under `session`. It takes the
session's commands and the wgpu render state from the widgets' context (`sw_panels`) and draws every track of the
session's eventfull store, following the session's time until a pan or zoom lets go. The Who track shows each act on
hardware as a span on its actor's lane: `decoders()` names it by its command and colours it by its outcome, and its
tooltip says who acted, on what authority, with which arguments and effects.
