---
id: SCR-5
title: Scripts converted to Rust or Python
status: planned
later: true
summary: A script that keeps to a subset of Rhai is converted to Rust or Python automatically.
related: [SCR-1, SCR-3, SCR-4, DEC-4, DEC-6]
---

Rust is for a decoder or an analysis that has to be faster, Python for a script that moves outside the app. A script
outside the subset is refused, with the lines that cannot be converted.
