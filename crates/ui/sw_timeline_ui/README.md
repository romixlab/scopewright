# sw_timeline_ui

The timeline panel: tracks of every source on one time axis, on eventfull's widgets.

Layer `ui`. `TimelinePanel` is a `ve_widget` widget that the open-widget menu offers under `session`. It takes the
session's commands and the wgpu render state from the widgets' context (`sw_panels`) and draws every track of the
session's eventfull store, following the session's time until a pan or zoom lets go. While the store has no track it
says how tracks get there.

Each recorded stream of a device has a lane, grouped by the device's parts. The Who track shows each act on
hardware as a span on its actor's lane: `decoders()` names it by its command and colours it by its outcome, and its
tooltip says who acted, on what authority, with which arguments and effects.

The commentary lane stands under the ruler with the project's comment threads. C on a selection opens the composer.
A post, reply or resolve there is a session command, sent as the person at the window. So an agent over MCP can do
all the lane does.
