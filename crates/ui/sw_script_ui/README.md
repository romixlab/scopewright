# sw_script_ui

The script tile: the editor, the list of what a script does before it runs, its output, and Run, Pause and Stop.

Layer `ui`. `ScriptView` is what the tile shows, apart from how it is drawn: the text being edited with the revision
it was read at, the check's report and the run.

`LayoutTextWidget` is the tile "Layout as text" (PLAT-9): the same editor over `layouts.text.get`, `check` and `set`.
What the editor needs of a text is the trait `Document`, which both implement.
