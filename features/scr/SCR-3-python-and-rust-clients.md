---
id: SCR-3
title: Python and Rust clients
status: planned
later: true
summary: A Python package and a Rust crate drive a running Scopewright over one connection that stays open.
related: [AI-1, AI-6, SCR-1, SCR-11]
---

A program opens one connection to `api.sock`, keeps it, and makes many calls and streams on it. The Rust client is
`sw_client`. The Python package `scopewright` comes from PyPI and is made from the `ApiBundle`, with typed stubs,
quantities with units and live tracks. A program has the rights of who started it (SCR-1).
