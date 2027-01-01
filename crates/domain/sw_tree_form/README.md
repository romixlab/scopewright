# sw_tree_form

What a person fills in for a value of a model: its fields, shaped by their types, with names, texts, units and ranges.

Layer `domain`. Written so far (DEV-5, DEV-24, FILE-15):

- `Form` and `Field`: a call, a write or a sink of a device, or the settings of a module the app has never seen.
- `Hint`, `docs`, `words`: what stands beside a field, from the model, held within limits.

The bytes and texts of a value are `sw_tree::value`'s. `sw_tree_ui` and `sw_module_form` draw a form.
