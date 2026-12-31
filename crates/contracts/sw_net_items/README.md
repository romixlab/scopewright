# sw_net_items

The items of a network capture: the frames, the headers of their layers, the connections they make up and what is wrong
with them.

Layer `contracts`, `no_std`. Every type here is stored in tapes, so the crate is on a stable wire line, now `w1.0`
(`wire` in `[package.metadata.wire_weaver]`). It names no type of a design-line crate.

- `Frame`, one captured frame with its bytes, the name of its interface and its comments: an instant item of the track `Packets`.
- `Interface`, an interface of the capture with its name, description and comments: an instant item at the start of the
  track `Interfaces`.
- `Ethernet`, `Vlan`, `Arp`, `Ipv4`, `Ipv6`, `Icmp`, `Tcp`, `Udp`: the fields of a header worth filtering on, each on a
  track of its layer. Each names its frame by `FrameNumber`.
- `Connection`, a span item over a TCP connection or an exchange over UDP.
- `Trouble`, what is wrong with a frame, in which layer and where.

`ITEMS` names the crate for a writer: its version, its wire line and the definitions a run carries. `schema/` holds the
JSON schema of the items, `tests/it` checks the types against the API snapshots of the releases.
