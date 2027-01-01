# sw_panel_files_ui

A panel file of a project in a tile, drawn with the widgets of the device panels, beside its text (DEV-41).

Layer `ui`, builds for wasm32. The tile is a widget of the kind `panel-file`, opened on a file `files/panels/NAME.kdl`. It
follows the file: a change shows as it is saved. A bad text names its line, and the last good panel stays.

Each device that the panel names is a `DevicePanel`. So a value is set by the same command, through the same gate and with the
same question as in the panels of the app. Before the first value it sets, the person allows the panel with the list of what it
sets. The permission is kept on this PC, never in the project, and no command gives it.

| Module | Holds |
|---|---|
| `widget` | The tile as a widget: its kind, what a layout saves |
| `tile` | The file followed, its text, what is wrong with it |
| `view` | The panel: its devices, settings and values, and what the person asked for |
| `places`, `seats` | Which connected device each entry stands for, and that device followed |
| `settings` | The settings of the project that the panel shows and sets |
| `entries` | The value of each entry, decoded when it is another one |
| `parts` | What each part shows, and why it is off |
| `allowed` | The list of what the panel sets, and the permission |
| `draw` | The card, sections, pages and rows |
| `arrange` | The lock, and a board for each grid and free area |
| `nest`, `hands` | Which board is arranged and where a part goes; a part picked, removed or dropped (DEV-43) |
| `palette`, `stock` | The list of parts that can be added, and the APIs of the connected devices for it |
| `moves` | The steps of the person on their way into the file |
| `leaves`, `course` | The widget of each part: values and controls, charts and lists |

A quiet panel costs its drawing alone: a part is worked out again only when a value, a setting or the API behind it moved.
`tests/it/speed.rs` measures 100 quiet parts against the aim of 0.5 ms; run it by hand in a release build.

`Drawing::placed` draws a `grid` and a `free` area as boards of `ve_board_ui` (DEV-42). A part that the person moves goes into the
text of the file and comes back as the panel that the file writes then. So the file stays the one truth, also for an undo.
