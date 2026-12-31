---
id: AI-13
title: Actors change feed
status: done
summary: The Agents panel follows `session.history.changes` and reads the actors area when an approval, a grant, an actor or the policy changed.
code:
  - crates/ui/sw_panels/src/changes.rs
tests:
  - crates/ui/sw_actors_ui/tests/it/follow.rs
agents:
  inside: how the Agents panel stays up to date
---

- The end of a timed grant or of a waiting call is no change: the panel reads again at that time.
- A feed that ended or was refused is opened again after a second, and the area read anew.
- Tests: `sw_actors_ui/tests/it/follow.rs`, `sw_panels/src/changes.rs`.
