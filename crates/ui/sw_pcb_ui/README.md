# sw_pcb_ui

A board's picture as a panel draws it: its parts with outline, line work and pins, each pin in the colour of what it carries.

`Drawn::new` makes a `ve_device::Board` of a `Picture` that `sw_pcb` read. Make it once, not in every frame. `Drawn::tone` gives the colour of a pin from what it carries and how the device's properties stand; the panel passes it to `ve_device::BoardPicture::contacts`.

A part whose outline cannot be filled is drawn as its box.

Layer `ui`.
