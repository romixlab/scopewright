# sw_data_ui

The Data page: what a project keeps beside its recordings, listed, taken in and shown.

Layer `ui`. Every action is a command of the area `data`, sent through the gate as the person at the window.

- `DataPanel`, the page: the bar, the list with its search and groups, the starts of an empty project and the details
  of the entry picked, which it gives to the window's Inspector and draws itself in a window without one; `DataWidget`, the page in the app's tiles; `DataWish`, what it asks the app to open.
- `Ways`, files dropped on the page, sent to `data.import`.
- `TableTile`, a table as it opens: its plot or a chart of `sw_plot_ui` above its rows, `RowsView`; `FileView`, a file.
