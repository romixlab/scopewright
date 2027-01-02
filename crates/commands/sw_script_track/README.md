# sw_script_track

Scripts tied to places of a project's timeline, which play starts (SCR-13): the `scripts.entries` commands and what runs
behind them.

- `Course` and `Engine` reckon when play meets each entry. They know no clock and no script.
- `Track` holds what the entries of one open project do: on or off, what is due, how each went last. Nothing of it is saved.
- `follow` is the task of one project that plays. It starts what is due through `sw_scripts`.
- `armed` starts the scripts of entries that a recording starts. `on_item` has those that wait for an item ask their filter of
  the recorded track, and starts their scripts for what matches (SCR-15).
- `EntriesArea` serves `scripts.entries`; `StartArea` serves `scripts.start`.

The timeline tells how it plays with `view.set_play`, at each start, stop, jump and turn, never per frame. A person agrees once to
what all entries do. The agreement names each entry with the text of its script and is kept on this PC, not in the project.

The app gives the rest through `TrackHost`. Tests of the engine use `FakePlay` (feature `test-support`), which has a clock of its own.
