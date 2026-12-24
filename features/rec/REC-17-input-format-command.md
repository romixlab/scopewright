---
id: REC-17
title: Inputs described over the command API
status: planned
summary: A list tells each input's scale, state, users, rate choices and size a second, and a command sets the rate.
related: [REC-14, REC-16, AI-1]
---

- `session.inputs.list` tells it, a row per input; `session.sources.list` keeps the names.
- `session.inputs.set_format` sets rate, bits and block of any source that offers a choice. Others refuse with the reason.
- A source that records refuses it.
