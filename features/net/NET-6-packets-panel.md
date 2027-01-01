---
id: NET-6
title: Packets panel
status: wip
summary: The packets of a capture as a table by a filter, with one packet as a tree and as bytes.
code:
  - crates/ui/sw_net_ui/src
  - crates/ui/sw_timeline_ui/src/packets.rs
  - crates/ui/sw_timeline_ui/src/packet_rows.rs
  - crates/domain/sw_net/src/places.rs
  - crates/domain/sw_net/src/streams.rs
tests:
  - crates/ui/sw_net_ui/tests/it
  - crates/ui/sw_timeline_ui/tests/it/packets.rs
  - crates/domain/sw_net/tests/it/late.rs
related: [NET-1, NET-5, NET-7, TL-380]
agents:
  area: network
  can: Open a table of packets, with the chosen one as a tree of fields and as bytes.
  reach: [net.open]
  words: [Wireshark, packet list, hex]
---

The widget kind `packets`, opened on the frames track of a capture.

- Done: the filter with its error marked and names completed, a list that reads on as it is scrolled, the arrow keys,
  the tree and the bytes linked with each other, a field copied as a filter.
- Done: "Packets..." in the menu of a frames lane, and "Packets of this connection" in that of a connection, on its span and on
  its row in a table. Both send `net.open`; `net.connection` gives the filter of a connection.
- Done: the packet selected in the panel is the item selected on the timeline. An item selected there selects its packet, also
  one of a packet lane of the same capture.
- Open: columns that sort and resize.
- A packet that came late to its track opens, selects and follows its connection as the others do.
