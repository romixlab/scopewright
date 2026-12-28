# sw_portwright_ui

Portwright's panels: power switches, the meter, plug state, USB Power Delivery offers, and the farm of many
dongles.

Layer `ui`. Each module is one panel, submitted with `sw_device_panels::role_panel!`; `meter` is the one to copy from.
[docs/wave.md](../../../docs/wave.md) walks through it. `farm` belongs to no role: it is a widget of its own.
