# sw_layout_commands

The `layouts` area of the command API: saved layouts, the widgets and tiles of the windows, XY views and panel lanes, and
what a tour of scripts changes of them.

Layer `commands`. `LayoutsArea` serves the area over a `LayoutHost`, the trait through which it reaches the app that serves
it. `sw_commands` implements that trait and mounts the area behind its gate. The gate asks this crate whether a call on
tiles is put to the person (`tiling::asks`). A command that reaches a tile its caller does not see looks here for the leave
the person gave (`tiling::approved`).
