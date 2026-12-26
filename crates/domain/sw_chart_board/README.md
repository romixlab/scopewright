# sw_chart_board

The open chart tiles of the app, each with a number: what it shows, what was read from it, and what a command wants it
to show instead.

Layer `domain`. A tile holds its `ChartTile` for as long as it is open. A command leaves a description for a tile that
is about to open, or for an open one by its number; the tile takes it before its next frame.
