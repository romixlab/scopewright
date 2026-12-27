# sw_project_reader

A `.wwt` project read without the app (SCR-11): what the Python package `scopewright` stands on, with nothing of
Python in it.

- `Project::open` opens a file to read. Only its index is read; nothing is written, repaired or locked, also while
  the app records into it. `Project::of` reads a session's captures the same way.
- `Project::runs` and `Run::tracks` list what there is. A name that several share is told, never guessed.
- `Track::samples` lays out a span of a series. Its samples are decoded side by side into buffers the caller gives, as
  recorded or scaled to the unit. `Track::overview` gives the least and greatest values from the stored summaries.
- `Track::events` gives the events of a span as columns: start, duration, and one typed column for each field.
- `Project::entries`, `table`, `grid` and `file` read the Data page.

What a read cannot give is told: a gap, an unfinished run and damaged bytes stand in the `notes` of what was read, and a
part that does not read is a `ProjectError` with its `ErrorKind`. All a file says is untrusted: each read has a named
`_MAX`.

Layer `domain`. Opening a file is native; the rest also builds for wasm32.
