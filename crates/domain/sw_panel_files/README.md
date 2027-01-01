# sw_panel_files

Panels as KDL files of a project: what a file says, what each part of it is bound to, and what it may set (DEV-41).

Layer `domain`, builds for wasm32. A panel is the file `files/panels/NAME.kdl` of a project. The words, the limits and the
check are those of `ww_panel` in ww_stdlib, and `ww_panel_kdl` reads the text. This crate adds neither a word nor a parser.

- `file` tells which files are panels and keeps the last good text beside the trouble of the one the file has now.
- `faults` tells all that is wrong with a text, each with its line, and where each part stands.
- `bind` finds what an entry names: an item of a device, or a setting of the project. The id of a setting is its key with `-`
  for each dot: `setting timeline-fold_lanes`.
- `fit` tells whether an item of a device's API can be shown or set the way a part wants, or why not as a sentence.
- `number` converts the numbers of a panel to the unit of the item, and reads what a person typed.
- `condition` works out the `off-when` lines.
- `places` tells which connected device an entry stands for.
- `part` judges one part: what it is bound to, what it shows and why it is off. The tile and the commands both ask it.
- `setting` reads the settings in use by their keys.
- `place` writes other places of parts into the text. Every other word, comment and space stays (DEV-42).
- `add` writes a new part into the text, with its device in `uses`, and `remove` takes one out (DEV-43). `step` is one of these
  or a move: what one undo takes back. `room` finds the place of a new part.
- `offer` tells the items of a device in their groups, each with the parts that fit it; `word` names these parts.
- `make` writes a new panel with items of one device. `name` gives ids and labels.
- `allow` lists what a panel sets and calls. The person allows that list once, and a changed list asks again.

Nothing here asks a device or draws: `sw_panel_files_ui` does, with the widgets of the device panels.
