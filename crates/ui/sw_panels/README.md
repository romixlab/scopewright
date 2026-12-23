# sw_panels

What every panel shares: the session's commands and the wgpu render state, handed to each widget through its
context.

Layer `ui`. The app puts the session's `sw_commands::Commands` into the widgets' shared context with `context`; a widget
of any `_ui` crate takes them in `Widget::init` with `commands`, and the window's wgpu render state with `render_state`.
A panel calls the command API through `Commands::served`, so every call passes the gate. A panel's reads and commands
run from its frames without blocking in `ve_basics::calls::Feed`: on a timer, or, through `following` and its `Changes`
trigger, after `session.history.changes` tells of a change it shows. `show` draws a panel in its widget.

`role_panel!` submits a panel of a role's device; its `DevicePanel` sends the requests. A request the policy asks the
person about waits: the panel shows the question at its foot, with Cancel as the default, and sends nothing before the
yes. No panel builds a question of its own. Destructive, permanent and reset ask, also together with persist. An effect
of persist alone does not ask: a panel's control says what it sets and can be moved back, so a setting acts at once. The
device view asks about persist too.
