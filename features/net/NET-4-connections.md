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
---

The two ends stand in one order whichever way a packet went. The number of a connection is that of `udp.stream`.

- Done: connections of UDP, a row each on the lane of the `connections` track.
- Open: TCP and its states.
