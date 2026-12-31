# sw_can_items

What a signal file makes of the frames of a CAN bus: messages with their signals, and the value of one signal.

Layer `contracts`, `no_std`. Every type here is stored in tapes, so the crate is on a stable wire line, now `w1.0`
(`wire` in `[package.metadata.wire_weaver]`). It names no type of a design-line crate.

- `CanMessage`, a span item over its frame: the message's name and its signals, each with the raw number and the scaled one.
- `SignalQuantity`, `SignalNumber` and `SignalState`, the value of one signal on a lane of its own, held until the next: with
  a known unit, without one, and with a name.

`ITEMS` names the crate for a writer: its version, its wire line and the definitions a run carries. `schema/` holds the
JSON schema of the items, `tests/it` checks the types against the API snapshots of the releases.
