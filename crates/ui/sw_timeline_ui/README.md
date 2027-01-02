# sw_timeline_ui

The timeline panel: tracks of every source on one time axis, and an events track's table and histogram.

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

The markers lane under it shows the project's markers, whoever put them: each with its kind, name and author. They show
on the ruler and in the overview too, and a click on one goes there.

An events lane's menu offers Analyse ▸ Rate, Table and Histogram. The rate is a series lane of the session. The table
(`EventTableWidget`) and the histogram (`HistogramWidget`) are widgets of the layout bound to the track, opened with
`layouts.open_widget`. They share one view context with the timeline (`sw_linked_ui`), so a selection, a hover or a
highlight in one shows in the others.

A series lane's menu offers Analyse ▸ XY with ▸ each other channel of its run. It opens the XY view (`XyWidget`), bound
to the pair: the lane's first channel across, the chosen one up. It shares the same view context, so a click on the
path puts the timeline's cursor at that sample's time. Its tube and grid are chosen on it, or by
`layouts.set_xy_tube`, `layouts.set_xy_grid`, `layouts.set_xy_screen` and `layouts.set_xy_selection`.

A field that is dragged by its name (`sw_fields_ui`) goes over the numbers of a lane, past the last lane into a new
one, or onto an axis of an XY view. The names in a pinned card and the heads of the event table are places to drag from.
The lanes, the drops on them and the reading of an XY path are in `sw_field_views_ui`.

While a project is shared by a link, the timeline names who looks from another PC, draws their pointers and selections, and
follows one of them after a click on the name. It tells where its own person looks. The app gives the two switches with
`give_cursor_choice` and keeps what `take_cursor_choice` returns.

Another view gives the timelines of its project a lane with `give_lane`, such as the Robot view its row of small pictures.
The lane shows in every window as long as the view holds it.

A series lane of several channels offers Operators ▸ Split channels: a lane per channel under it, saved with the project.
Operators also makes a lane of the series alone, such as its integral, or of it and another picked from a list, such as
their product.
