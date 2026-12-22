# Portwright panels: mockups

Design only, no app code. Open a page in a browser: it answers clicks, drags and hovers. `?light` shows the light
theme, `?still` stops the motion. Pictures are in [png/](png), made by `node shots.mjs`. 1 CSS px is 1 egui point.

## Overview, three designs

All three show the same nine situations of the same dongle.

| Page | Idea | Good at | Weak at |
|---|---|---|---|
| [A, Path](overview-a.html) | The wires from the computer to the device. A gap in a wire is the switch. | What is connected to what, and why the device has no power | The past, beyond the short trace |
| [B, Board](overview-b.html) | The real board with its parts and pins | Finding a pin or a part on the bench | Height; the switches are small |
| [C, Lanes](overview-c.html) | Each part as a lane of the last 8 s, with the switch at now | The order of events; the same look as the timeline | Repeats the timeline when that is open |

Recommended: A as the overview. The board of B serves the Pins panel, and the lane of C the narrow strip.
