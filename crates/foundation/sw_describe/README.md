# sw_describe

What a person and an agent read of an item: its line, label, class, rows and fields, told once per item type (AI-20).

- `Describe`: the crate that owns an item type implements it once.
- `Description`: one item as text, with the rows of its details and its fields.
- `Row::main`, `Row::outcome` and `Row::in_title`: where a card says a row.
- `Description::measured`: a number with the decimals its field states.
- `Describers`: the `Describe` of every type the app knows.

Layer `foundation`, no dependencies on the workspace. The timeline draws a description; `capture.items` answers with it.
