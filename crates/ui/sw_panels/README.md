# sw_panels

What every panel shares: the session's commands, and the window a widget is in.

Layer `ui`. The app puts the session's `sw_commands::Commands` into the widgets' shared context with `context`; a widget
of any `_ui` crate takes them in `Widget::init` with `commands`.

Each OS window has a thread and an egui context of its own. `Home` is the window a widget is in: the widget makes it in
`Widget::init`, points it at the new window in `Widget::moved`, and takes its wakes and the GPU from it. `sw_across::Across`
holds what the windows show alike.

`puck` says which timeline or chart a 3D mouse moves: the one used last in the window with the focus. A panel shows a
chart through `puck::chart`.

`preview` says where a window shows what a camera sees now. A panel calls `preview::tell` as it draws one, and the app
blanks the place on each picture and film an agent gets.

`tell_made` and `take_made` hand a panel file made in one window to its tile, which opens unlocked (DEV-43).

`pictured` says whether the pixels of a pass go into a picture or a film, so a panel leaves out what is for the person at the
window alone.

A panel calls the command API through `Commands::served`, so every call passes the gate. A panel's reads and commands
run from its frames without blocking in `ve_basics::calls::Feed`: on a timer, or, through `following` and its `Changes`
trigger, after `session.history.changes` tells of a change it shows. `show` draws a panel in its widget.

The panels of a device build on `sw_device_panels`, which adds the device, its requests and the question before a
dangerous one.
