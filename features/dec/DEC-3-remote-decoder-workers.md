---
id: DEC-3
title: Remote decoder workers
status: planned
summary: Heavy decoding runs in a worker on another machine, over wire_weaver.
---

The session stays in the app's process; the worker is reached over wire_weaver (`sw_link`).
