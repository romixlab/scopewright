# sw_tiling

The tiles of the app's windows as the commands know them:
what each window tells, what an arrangement makes of a desk, whether the person is asked, what undoes it.

Layer `domain`, builds for wasm32. `sw_commands` keeps the one `Tiling` behind a lock, asks a `Plan` what a call makes of a
desk, and orders the desk from the app through a `Tiler`. `Told` waits for what the windows tell. The desks are the values of
`sw_layouts::tiles`.
