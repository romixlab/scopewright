# sw_panels

What every panel shares: the session's commands, the window a widget is in, and what all windows show alike.

Layer `ui`. The app puts the session's `sw_commands::Commands` into the widgets' shared context with `context`; a widget
of any `_ui` crate takes them in `Widget::init` with `commands`.

Each OS window has a thread and an egui context of its own. `Home` is the window a widget is in: the widget makes it in
`Widget::init`, points it at the new window in `Widget::moved`, and takes its wakes and the GPU from it. `Across` holds
what the windows show alike, a value per type; a change wakes the windows that show it, no other. `across::time` is one
clock for all windows.

A panel calls the command API through `Commands::served`, so every call passes the gate. A panel's reads and commands
run from its frames without blocking in `ve_basics::calls::Feed`: on a timer, or, through `following` and its `Changes`
trigger, after `session.history.changes` tells of a change it shows. `show` draws a panel in its widget.

`role_panel!` submits a panel of a role's device; its `DevicePanel` sends the requests. A request the policy asks the
person about waits: the panel shows the question at its foot, with Cancel as the default, and sends nothing before the
yes. No panel builds a question of its own. Destructive, permanent and reset ask, also together with persist. An effect
of persist alone does not ask: a panel's control says what it sets and can be moved back, so a setting acts at once. The
device view asks about persist too.
