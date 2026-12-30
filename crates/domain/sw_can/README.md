# sw_can

CAN buses: frames on a track, frames to send, the table of a panel, logs of other programs.

Layer `domain`, builds for wasm32, no egui.

- `FrameDescriber` tells a received frame (`ww_can_bus::RxFrame`) as its identifier and data in hex, classed data,
  remote or FD. Its fields `id`, `extended`, `length`, `data` and `kind` are what a filter, the event table and the
  histogram read (CAN-2).
- `wire::frame_bits` counts a classic frame's bits on the bus from its start of frame to its end of frame, stuff
  bits included, and `wire::frame_time` turns them into a time at a bit rate.
- `check` says whether a bus can carry a frame, `item_path` finds an item of a bus in a device's API (CAN-7).
- `table::FrameTable` holds the last frames and a row per identifier with its count, period and changed bytes (CAN-5).
- `signals` and `health` tell decoded messages and errors on the bus as text (CAN-6, CAN-9).
- `bench::BusFile` is what a project keeps of a bus: its DBC file, its lanes and its saved frames.
- `log` reads the lines of `candump -l`. A log in Vector's ASC is known by its head and not read yet (CAN-8).

The fuzz target `can_log` reads any bytes as a log; its corpus is replayed by the tests.
