# sw_data_commands

The `data` area of the command API: the entries, tables, files, imports, steps, recipes, settings and places of a project,
and which of its calls ask the person.

Layer `domain`. `DataArea` serves the area over a `DataHost`, the trait through which it reaches the app that serves it.
`sw_commands` implements that trait and mounts the area behind its gate. The gate asks this crate how a call on data is
ruled (`asks::ruled`) and what its question shows (`shown::Shown`). A command that takes a place, writes a file or sends
data away looks here for what the gate left for it.

`calls` calls a module by its menu entry (DATA-26). It makes the person's yes in one place, from what the gate left.
