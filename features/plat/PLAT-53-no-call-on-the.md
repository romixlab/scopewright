---
id: PLAT-53
title: No call on the GUI thread
status: done
summary: Every call of the window runs as a promise on the session's tokio runtime, and a frame only reads the answers.
code:
  - crates/product/scopewright/src/session.rs
  - crates/domain/sw_session_host/src/host.rs
  - crates/foundation/sw_settings/src/calls.rs
tests:
  - crates/product/scopewright/tests/it/projects.rs
agents:
  inside: how the window stays quick while calls run
---

Every call of the window runs as an im_promise promise on the session runtime, tokio workers named `sw-session`
(`session.threads`, 2 by default), and a frame only reads the answers. The panels take the promise client wire_weaver
generates for `Scopewright` (`sw_panels::Api`); the receive, watch and tree streams are `Follow`s. A read failing for a
transient reason is tried again. Limits, retries and the slow-call and slow-frame thresholds are the `calls.*` settings.
The commands' disk work (`session.open`, `session.recent`, `tapes.open_file`, `analyses.keep`, `layouts.import`) runs
through `Tasks::blocking`, on tokio's blocking pool. U0002 `ui-blocking-call` also flags hand-polled futures
(`futures_lite::future::block_on`, `Context::from_waker`). Code: `crates/product/scopewright/src/session.rs`,
`sw_session_host/src/host.rs`, `sw_panels/src/caller.rs`, `sw_settings/src/calls.rs`. Tests: `tests/it/projects.rs` (frames
go on while an open's disk work is held), the UI crates' kittests on a manual runtime.
