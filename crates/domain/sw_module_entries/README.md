# sw_module_entries

The entries that the modules in use put into the app's menus: what each fits, what it runs, and why it is off.

Layer `domain`. `entries` reads the shape files of the modules in use and starts none of them. The command
`data.module_entries` (`sw_data_api`) answers its pages, and the menus of the app draw the same list. A module that is off,
waits for the person or was withdrawn is not in use, so it has no entries.

`clicked` makes what a module that an entry calls is told of what was clicked: kinds, spans, columns and counts, and no name
(DATA-26).

An entry permits nothing. A menu that shows one starts its work the way the app's own menu does, with the same questions.
