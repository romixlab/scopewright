---
id: NET-4
title: Connections
status: wip
summary: Each connection is a row on the timeline with its packets, bytes, start, end and state.
code:
  - crates/decoders/sw_decode_net/src/flows.rs
  - crates/domain/sw_net/src/describe/connection.rs
tests:
  - crates/decoders/sw_decode_net/tests/it
related: [NET-1, NET-7]
agents:
  area: network
  can: Read the TCP and UDP connections of a capture, with packets, bytes, start, end and state.
  reach: [capture.items, net.connection]
  words: [stream, conversation, flow, session]
---

The two ends stand in one order whichever way a packet went. The number of a connection is that of `tcp.stream` or
`udp.stream`, by which a packet filter picks its packets (NET-5).

- A connection of TCP or UDP has a row on the lane of the `connections` track.
- TCP tells who opened it and whether it is opening, open, closing, closed or reset.
- A SYN on ends whose connection is over begins the next one.
