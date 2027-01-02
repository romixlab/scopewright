# sw_panel_commands

The `panels` area of the command API: it lists and checks the panel files of a project, reads what their parts show, and sets
or calls by a part.

Layer `commands`. `PanelsArea` serves the area over a `PanelHost`, the trait through which it reaches the app that serves it.
`sw_commands` implements that trait and mounts the area behind its gate. What a part shows and why it is off comes from
`sw_panel_files`, which the tile of a panel draws from too.

`set` and `press` send the write or the call of the item behind the part to the command API, as the caller who asked. So the
gate judges that item with its own effects, and the person is asked as for a write without a panel. The person's permission
for the list of a panel is only told here (`list`), never used and never given.
