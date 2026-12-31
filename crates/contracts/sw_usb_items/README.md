# sw_usb_items

The items of a USB capture, beside those of any capture in `sw_net_items`.

Layer `contracts`, `no_std`. Every type here is stored in tapes, so the crate is on a stable wire line, now `w1.0`
(`wire` in `[package.metadata.wire_weaver]`). It names no type of a design-line crate.

- A packet of USB is captured as a `Frame` of `sw_net_items`, as any other packet, with a link type of USB.
- `Usb` is what its header says: the device and the endpoint, the kind of transfer, the request of a control transfer, and
  how a transfer ended. It is an instant item of the track `usb` and names its frame by `FrameNumber`.

`ITEMS` names the crate for a writer: its version, its wire line and the definitions a run carries. `schema/` holds the
JSON schema of the items, `tests/it` checks the types against the API snapshots of the releases.
