---
id: NET-10
title: Capture without loss at full rate
status: planned
summary: A memory ring shared with the kernel lets the helper keep up with a gigabit of the smallest packets.
related: [NET-8]
---

Now each packet is copied by a system call, and 90 % of the helper's time is spent in the kernel. A ring (`TPACKET_V3`) hands
over blocks of packets instead.

- The ring needs memory mapped from the kernel, so it needs more unsafe code than `sw_packet_socket` has.
- The trait `Tap` of the helper is the place for it. The arguments and the output stay the same.
