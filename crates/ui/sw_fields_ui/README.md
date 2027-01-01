# sw_fields_ui

A field dragged by its name, and the same as entries of a menu.

Layer `ui`. A widget with the name of a field calls `pick_up` and `menu`; a view that takes fields calls `offer` with the
room for them and what a drop does. That is the one place where a new target joins. A drop and an entry both come to a
`Put`, which `Puts` sends as a command of `session.fields`.

`item` is what is picked up at a device: a panel whose parts are unlocked takes it by `offer_item`, recorded or not (DEV-43).

`DeviceFields` finds the track of a device's value, so a name in a device's tree is dragged like that of a lane.
