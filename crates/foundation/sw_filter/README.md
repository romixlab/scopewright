# sw_filter

The core of every filter of items (TL-380, NET-5): tests of the named fields of an item, joined by and, or, not.

- `Names`: the names a filter may use and the kind of value each has. A crate that owns items implements it.
- `Builder`: makes a `Filter` of single checks. A language calls it: `sw_script_rhai` with one expression of the scripts,
  `sw_net` with the display filters of packets.
- `Found`: takes the fields of one item in one walk and answers every check. It is used again for the next item.
- `Evaluate`: works out a leaf that is no test of one field. It is asked only about an item the checks do not settle.
- `Filter::range`: the filter as a plain range of one number, where it is one.

Layer `foundation`, no dependencies on the workspace, `no_std`. It knows neither packets nor a language.
