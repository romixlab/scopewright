# sw_device_panels

What the panels of a device share: the panel itself, its role, its questions, its live feed.

- `DeviceView` and `role_panel!`: a drawing of one model of a device, submitted as a panel that a layout opens.
- `RoleWidget`: the widget of every such panel, saved as its kind, its role and its path.
- `DevicePanel` and `DeviceCard`: the device of a role, its state, the requests to it and the card the panel draws in.
- `PanelApi`: the command API of such a panel, on a caller of its own that asks the person.
- `LiveFeed` and `PlanPace`: what a device sends, given to the live values that the small lanes draw.
- `firmware`: how far the session's firmware updates are, and the commands of the `firmware` area.

A request the policy asks the person about waits: the panel shows the question at its foot, with Cancel as the default,
and sends nothing before the yes. No panel builds a question of its own. Destructive, permanent and reset ask, also
together with persist. An effect of persist alone does not ask: a panel's control says what it sets and can be moved
back, so a setting acts at once. The device view asks about persist too.

Layer `ui`. It builds on `sw_panels`, which holds what every panel shares and never depends on this crate.
