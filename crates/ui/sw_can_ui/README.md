# sw_can_ui

CAN panels: the frame table, send and periodic messages.

Layer `ui`. `CanPanel` shows one bus of a device: its frames as they came or a row per identifier (CAN-5), and a frame
typed in hex to send (CAN-7). `CanWidget` puts it in a tab, opened from the device view as the view of `ww_can_bus::Can`. It also opens on a
recorded track, such as a bus of a log read from a file: the frames and the signals are the same, and nothing is sent.

The tests drive the panel over the command API with the fake CAN adapter of `sw_fake_can_bus`. Frames go once
or on a timer, and the project keeps saved ones (CAN-7). A DBC file names the signals (CAN-6).
