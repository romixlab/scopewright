# sw_plot_ui

The plots of a project's tables: columns over each other, families of tables, maps of grids and the charts of the sciences.

Layer `ui`. It opens no entry and sends no command: the tile that holds a view does.

- `PlotView`, the plot of a table with its legend, its menus and what is drawn on it for a step; `StillPlot`, a copy of it
  for a picture.
- `FamilyView`, tables of the same columns over each other; `MapView`, a grid as a map with a cut.
- `kind`, a chart of the sciences in the place of a table's plot, with its inputs and what was read from it.
- `controls`, the bar over each of them.
- `OpenTable` and `OpenGrid`, what a view shows; `Reader`, where it reads, off the frame; `Picked`, the rows and columns
  picked in one table, shared by its tiles; `Checked`, the limits of a table held to its rows.
