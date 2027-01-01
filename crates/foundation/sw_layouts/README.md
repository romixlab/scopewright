# sw_layouts

Layout files: save, load, export; roles bound to sources, pinned to a device where the person chooses.

Layer `foundation`.

A `Layout` holds the widgets with their sources by role and the app shell's arrangement. `Current` is the layout
loaded now. `Shelf` keeps the saved layouts, one JSON file each in the folder of saved layouts of `sw_paths`.

A file is written whole or not at all, and export never writes over a file. A `LayoutName` is a file name and never
names another path. The web has no folder for a shelf.

`text` writes a `Layout` as KDL 2.0 and reads it back: one tree of windows, splits, tabs and tiles, with tracks by the
role of their device and their path. It refuses a text over its limits and says the line of each error. `make_safe` takes
out of a text what only the person opens: a program in a terminal, and a project that is not open.
