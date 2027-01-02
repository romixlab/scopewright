# sw_data_commands

The `data` area of the command API: the entries, tables, files, imports, steps, recipes, settings and places of a project,
and which of its calls ask the person.

Layer `commands`. `DataArea` serves the area over a `DataHost`, the trait through which it reaches the app that serves it.
`sw_commands` implements that trait and mounts the area behind its gate. The gate asks this crate how a call on data is
ruled (`asks::ruled`) and what its question shows (`shown::Shown`). A command that takes a place, writes a file or sends
data away looks here for what the gate left for it.

The modules depend one way. `leaves` holds the names of the commands and what the gate left for each, `ruling` what
the gate rules and shows; the commands use both. `asks` and `shown` answer the gate. `desk` holds what the process and
its sessions keep, below the traits of `host`. `edited`, `in_use`, `jobs` and `datasets` are what several commands
share.

`calls` calls a module by its menu entry (DATA-26). It makes the person's yes in one place, from what the gate left.
