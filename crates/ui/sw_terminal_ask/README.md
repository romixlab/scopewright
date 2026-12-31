# sw_terminal_ask

The way to a terminal from any panel.

Layer `ui`. A control calls `ask_for_terminal` with a `TerminalAsk`; the panel's tile hands it on with `tell_terminal`, and the
app takes it with `take_terminal` and brings that tile to the front, or opens it.

The crate of the tile that runs a shell on this PC submits a `ShellTile`; `new_shell` makes one, and `has_shell` says why an
app has none.
