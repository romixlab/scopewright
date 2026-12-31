# sw_camera_ui

The Camera view: the frame of a recorded camera at the playhead, its number and time, and the steps from frame to frame.

Layer `ui`. The view is a widget of the kind `camera`, opened on a camera's track. It reads and steps through the `camera`
commands, so an agent does the same. The pictures come from `sw_camera::Pictures`; without a source of them the view says that
it shows none.

| Module | Holds |
|---|---|
| `widget` | The view in a tile: its kind, what a layout saves |
| `panel` | A frame of the view: the picture, what is said of the frame, the buttons |
| `model` | The playhead followed, the frame there read, the steps asked for |
| `place` | The place of the picture, and what it says while there is none |
| `keys` | The two keys that step, and which of several views takes them |
