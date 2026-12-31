---
id: NET-1
title: Network packets
status: wip
summary: A network capture opens as packets on the timeline and in a table, decoded layer by layer, with a filter.
related: [NET-2, NET-3, NET-4, NET-5, NET-6, NET-7, NET-8, NET-9]
agents:
  inside: the whole that NET-2 to NET-9 tell in parts
---

A capture opens into the session: its frames on one track, a track per layer beside it, and the connections. Everything is
also a command of `net`, so an agent and a script read the same.

- The frames are stored as captured. The tree of a packet is made when it is asked for and is never stored.
- A layer's track holds the fields worth filtering on. Each item names its frame by the frame's number.
- The dissectors are written from the standards, one file per protocol.
- Later: DNS, DHCP, TCP reassembly, HTTP and TLS.
