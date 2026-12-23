---
id: REC-16
title: Levels over the command API
status: planned
summary: An agent reads the level of any input, as a stream or once over a time, without recording it.
related: [REC-13, REC-15, AI-1]
---

- `session.inputs.readings` streams lowest, highest, average, held peak and samples over range per channel. It opens what it needs and closes it at its end.
- `session.inputs.reading` answers once over a time, for an agent that follows no stream.
- An input used by another program is told as held, or refused by `reading`. `readings` takes it over when asked to.
- Both count as actuating, as they open a device.
