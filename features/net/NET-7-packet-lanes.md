---
id: NET-7
title: Packet lanes
status: done
summary: The packets that pass a filter as a lane of their own, such as those of one connection.
code:
  - crates/contracts/sw_analyses_api/src/packets.rs
  - crates/domain/sw_producers/src/packets.rs
  - crates/domain/sw_jobs/src/packets.rs
  - crates/ui/sw_net_ui/src/lane.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/packet_lane.rs
  - crates/ui/sw_net_ui/tests/it/lane.rs
related: [NET-5, NET-6, TL-263]
agents:
  area: network
  can: Keep the packets that pass a filter as a lane of their own, such as one connection.
  reach: [session.analyses.start#Packets]
  words: [packet lane]
---

`session.analyses.start` with the settings `Packets { filter, label }` on a frames track gives a lane under it with the frames
that pass the filter. The filter is that of `net.packets`, so the lane holds what the Packets panel lists.

- An empty or wrong filter is refused with its place and the reason; no job starts.
- A capture has up to 64 packet lanes. A lane is a frames track itself: the panel opens on it, and it takes lanes of its own.
- The lane is saved with the project, with its data or to be computed again (`analysis.packets` in the settings).
- `tcp.stream` and `udp.stream` need the numbers that the network decoder counted. A capture decoded before a decoder named
  its inputs has none, and such a filter is refused: attach the decoder again.
