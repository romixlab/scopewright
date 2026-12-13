# sw_panels

What every panel shares: the session's commands and the wgpu render state, handed to each widget through its
context.

Layer `ui`. The app puts the session's `sw_commands::Commands` into the widgets' shared context with `context`; a
widget of any `_ui` crate takes them in `Widget::init` with `commands`, and the window's wgpu render state with `render_state`. A panel calls the command API through
`Commands::served`, so every call passes the gate. `Feed` runs a panel's reads and commands from its
frames without blocking: on a timer, or following `session.changes` so that it reads only what changed. `show` draws a
panel in its widget.
