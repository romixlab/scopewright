# sw_can_ui

CAN panels: the frame table, send and periodic messages.

Layer `ui`. `CanPanel` shows one bus of a device: its frames as they came or a row per identifier (CAN-5), and a frame
typed in hex to send (CAN-7). `CanWidget` puts it in a tab, opened from the device view as the view of `ww_can_bus::Can`.

The tests drive the panel over the command API with the fake CAN adapter of `sw_fake_can_bus`. Frames on a timer are not
written yet: their button is off and says so.
