# sw_net_ui

The Packets panel: a capture's packets by a filter, one of them as a tree and as bytes.

Layer `ui`. The panel is a widget of the kind `packets`, opened on the frames track of a capture. It reads through the
`net` commands, so an agent sees the same.

| Module | Holds |
|---|---|
| `widget` | The panel in a tile: its kind, what a layout saves |
| `panel` | What is asked and shown, a frame of the panel |
| `filter` | The line of the filter: what is wrong in it marked, names offered |
| `lane` | The button that makes a lane of the filter |
| `link` | The packet selected here and on the timeline |
| `complete` | The names that fit at the cursor |
| `fields` | The names of the fields, and the filter a field makes |
| `model` | The packets of one filter, read page by page |
| `list` | The packets, a row each, only those in sight laid out |
| `selected` | The selected packet and the field chosen in it |
| `tree` | Its fields, as layers that fold |
| `bytes` | Its bytes, linked with the fields |
