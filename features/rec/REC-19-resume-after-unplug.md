---
id: REC-19
title: Recording goes on after an unplug
status: planned
summary: An input unplugged while it records goes on by itself on the same tracks when it comes back, with the missing time marked.
related: [REC-6, TL-4, DEV-19]
---

- Only the same device on the same port goes on, and only if it recorded when it went.
- Another port is a new input, with the offer to use it as the missing one.
- Waiting ends with Stop waiting, with a stop of everything, or as the project closes.
- `session.inputs.when_back` chooses between going on and waiting for a click.
