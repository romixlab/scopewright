# sw_across

What all OS windows of the app show alike: one value per type, the windows that show it, and one clock.

Layer `ui`. Each OS window has a thread and an egui context of its own, so what windows share cannot sit in egui's
data. `Across` holds it. A change wakes the windows that show the value, no other. `time` is one clock for all windows:
egui counts each window's time from that window's start.

The app gives the object to each window it opens with `Across::join`. A widget finds it with `Across::of`, and
`sw_panels::Home` takes it along when the widget moves to another window.
