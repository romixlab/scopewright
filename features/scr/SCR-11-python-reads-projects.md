---
id: SCR-11
title: Python reads projects without the app
status: done
summary: The Python package `scopewright` opens a project and gives its samples, events, summaries, tables and files.
code: [crates/faces/sw_py/src/lib.rs, crates/domain/sw_project_reader/src/lib.rs, crates/domain/sw_reader/src/samples.rs]
tests: [crates/domain/sw_project_reader/tests/it/main.rs, crates/faces/sw_py/tests/test_samples.py, crates/faces/sw_py/tests/test_events.py]
related: [SCR-3, DATA-1, AI-20]
agents:
  area: scripts
  can: Read a saved project in Python as arrays and tables, without the app.
  reach: ["python -c \"import scopewright\""]
  lacks: The package is built from the source and is not on PyPI.
  words: [numpy, pandas, Polars, Arrow, notebook]
---

`scopewright.open(path)` reads a project with the reader of the app. It never writes, repairs or locks the file, also
while the app records into it. Only the index is read at the open; samples are decoded when an array is asked for,
several pieces at once, straight into the numpy array.

- Runs and tracks are found by name. A name that occurs twice is told, with how to reach each.
- Samples come as recorded or scaled, with the exact rate, the unit and the gaps. A gap, an unfinished run and damage
  are always told, by a warning or an exception of their own.
- Events and tables are typed columns: numpy arrays, and an Arrow stream that Polars, pyarrow and pandas take.
- An overview of a track is read from the stored summaries.
- The Data page is read by path: tables, grids, pictures and files.

The same package puts values of a program on the timeline of the running app (SCR-3). The package is built from the repository and is
not on PyPI; `just test-py` builds and tests it.
