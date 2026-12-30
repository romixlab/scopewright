# sw_net_ui

The Packets panel: a capture's packets by a filter, one of them as a tree and as bytes.

Layer `ui`. The panel is a widget of the kind `packets`, opened on the frames track of a capture. It reads through the
`net` commands, so an agent sees the same.

| Module | Holds |
|---|---|
| `widget` | The panel in a tile: its kind, what a layout saves |
| `panel` | What is asked and shown, a frame of the panel |
| `model` | One read of the session: the packets asked for and the one selected |
| `list` | The packets, a row each |
| `tree` | The fields of the selected packet |
| `bytes` | Its bytes, those of the selected field marked |
