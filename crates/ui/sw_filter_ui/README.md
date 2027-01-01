# sw_filter_ui

The line a filter is typed in: what is wrong marked, the names that fit at the cursor offered.

Layer `ui`. The Packets panel and the filter of a lane both use it. It knows no language: the panel gives the names and
the check of the text.

| Module | Holds |
|---|---|
| `line` | The field, what is wrong with its text, the list of names |
| `under` | Examples and all names under the field, each written by a click |
| `complete` | The names that fit at the cursor, and the part of a text to mark |
