# sw_panels

What every panel shares: the session's commands, handed to each widget through its context.

Layer `ui`. The app puts the session's `sw_commands::Commands` into the widgets' shared context with `context`; a
widget of any `_ui` crate takes them in `Widget::init` with `commands`. A panel calls the command API through
`Commands::served`, so every call passes the gate.
