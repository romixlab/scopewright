# sw_describe

What a person and an agent read of an item: its line, label, class, rows and fields, told once per item type (AI-20).

- `Describe`: the crate that owns an item type implements it once.
- `Description`: one item as text, with the rows of its details and its fields.
- `Describers`: the `Describe` of every type the app knows.

Layer `foundation`, no dependencies. The timeline draws a description; `capture.items` answers with it.
