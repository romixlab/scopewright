# sw_orient_ui

The Orientation view shows the model of a track that says an orientation, large: as the track has it under the pointer while
that is over the lane, else at the playhead, else now while the track records.

Layer `ui`. The view is a widget of the kind `orientation`, opened on a track by `layouts.open_widget` or by *Show large* in the
menu of the lane. The convention and the turn come from `sw_turns`, the mesh file of the project from `sw_models_ui`, which
gives the lane the same model. Drawing and camera are `ve_view3d`'s. The turn is read in the frame that shows it.

| Module | Holds |
|---|---|
| `widget` | The view in a tile: its kind, what a layout saves |
| `panel` | A frame of the view: the head, the words, the model |
| `reading` | The time shown, the convention and the turn there |
| `body` | The model with the ground and the axes, and how it is turned |
| `choice` | The choice of the model, kept with the project |
| `finding` | *Find from the data*: the ranked answers of `session.orientations.find`, each with its error |
| `motions` | The mounting by three motions: level, tilted forward, turned left |
| `asking` | A question to the session on its way, and its answer |
| `keeping` | The answer picked, set by `session.orientations.set` |
