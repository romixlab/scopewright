# sw_tree

A device's interface tree from introspection: call any method, read and write any property, watch any stream.

Layer `domain`. Written so far (DEV-5):

- `device`: what a role's slot holds and the model of its device's API. Every request goes to it by role, through
  the session's `devices` mount and so through the gate.
- `Path`: an item by ids and array indices, and as text by name, `bank[0].enabled`.
- `Form` and `Field`: what a person fills in for a call, a write or a sink, shaped by each value's type.
- `value`: an answer as JSON (quantities with their units, as the MCP face) or in Rust's debug form.
- `Watch`: the latest items of a watched stream.
- `walk`: each place a trait with a dedicated view is reached, for "open all known traits".

`sw_tree_ui` draws it.
