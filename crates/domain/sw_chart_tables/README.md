# sw_chart_tables

Charts of the sciences from the tables of a project: fits, calibrations, spectra, chromatograms, decays (DATA-21).

Layer `domain`, builds for wasm32, no egui.

- `offers_of` says which kinds of `ve_chart_doc` the columns of a table fit, and what the others lack.
- `TableChart` is what a chart of a table shows: a document of `ve_chart_doc` whose `data.table` is the table's path and
  whose `input` names a column for each role. `TableChart::first` chooses the columns by their units, names and roles, and
  takes settings from the conditions of the table. A tile saves it, and `charts.read` takes the same document.
- `Tables` gives the tables of a project to such a document. Only the columns that the chart takes are read.
