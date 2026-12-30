---
id: NET-7
title: Packet lanes
status: planned
summary: The packets that pass a filter as a lane of their own, such as those of one connection.
related: [NET-5, TL-263]
---

One more kind of `session.analyses.start` beside the filter of TL-263: it takes a packet filter instead of a range of one
number, and gives a lane under the frames track with the frames that pass.
