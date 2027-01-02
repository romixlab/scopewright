---
id: NET-3
title: Dissectors
status: wip
summary: Ethernet, VLAN, ARP, IPv4, IPv6, ICMP, TCP and UDP are read into fields and a track per layer.
code:
  - crates/foundation/sw_dissect/src
  - crates/decoders/sw_decode_net/src
  - crates/domain/sw_net/src/describe
tests:
  - crates/foundation/sw_dissect/tests/it
  - crates/decoders/sw_decode_net/tests/it
related: [NET-1]
agents:
  area: network
  can: Read Ethernet, VLAN, ARP, IP, ICMP, TCP and UDP headers as fields, a track per layer.
  reach: [net.packet, net.fields, capture.items]
  lacks: DNS, HTTP, TLS and other protocols above TCP and UDP show as bytes.
  words: [dissector, header, protocol]
---

A dissector is one file of `sw_dissect` and one line in its list. It claims its bytes by the number of the layer before it.

- Done: Ethernet, VLAN, ARP, IPv4, IPv6 with its extension headers, ICMP, ICMPv6, TCP and UDP.
- Bytes that no dissector claims show as data.
- A layer has a lane once a packet has it; so have the connections and the troubles. The tracks without an item stay on the
  list of `capture.tracks` with their output in the name (`DecoderKind::showing_found`, `TrackNames`). Test: `sw_commands_tests/tests/it/packets.rs`.
- A cut or damaged frame shows what was read; the `troubles` track says what is wrong and where.
