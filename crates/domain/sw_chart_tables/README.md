# sw_chart_tables

Charts of the sciences from the tables of a project: fits, calibrations, spectra, chromatograms, decays (DATA-21); and
S-parameters and Smith charts (TL-375).

Layer `domain`, builds for wasm32, no egui.

- `offers_of` says which kinds of `ve_chart_doc` the columns of a table fit, and what the others lack.
- `TableChart` is what a chart of a table shows: a document of `ve_chart_doc` whose `data.table` is the table's path and
  whose `input` names a column for each role. `TableChart::first` chooses the columns by their units, names and roles, and
  takes settings from the conditions of the table. A tile saves it, and `charts.read` takes the same document.
- The columns of an S-parameter are found by name and unit: `S21 (dB)` with `S21 (°)`, `|S21|` with a phase, `Re(S21)` with
  `Im(S21)`. What else the names say tells curves apart: `S21 warm`. The condition `Z0` is the reference, else 50 Ω.
- `listed` gives the tables of a project with their columns, without opening them; `Other` is one of them opened, or why it
  can't be read.
- `Tables` gives the tables of a project to such a document. Only the columns that the chart takes are read.
