# sw_tree_ui

The generic device view: the interface tree with calls, property editors and stream watchers.

Layer `ui`. `DeviceApiWidget` is the view as a tab of kind `device-api`, opened on a device's role with
`layouts.open_widget`; `TreePanel` is the view itself (DEV-5). By concern:

- `level`, `label`: the tree, arrays stacked one element at a time or unrolled, the index selector.
- `method`, `editor`: a call's arguments, each with an editor shaped by its type.
- `property`: Read, Write and the value to write.
- `stream`, `watching`: Watch and Stop, the items that came; Send for a sink.
- `outcome`: an answer as JSON or in Rust's debug form, an error of the API apart from a failure.
- `dedicated`: the dedicated views a `_ui` crate has for a trait, for one place or every place.
- `header`: the root trait, the settings and "open all".
- `maker`: "Make a panel", the ticked items as a panel file of the project (DEV-43).
- `state`, `request`, `panel`: what the view knows of each place, and the requests it sends through the gate.
  `panel/renewal` reads the API anew when the device changed, `panel/in_slot` holds what a slot's part keeps.

`sw_tree` holds the model; the tests drive the view over the fake Portwright.
