---
id: TL-8
title: Hub recording test times out under load
status: bug
summary: "`ww_hub.rs`'s stamped-item test failed once with `a tape: DeadlineExceeded(Timeout)` while four crates' tests ran at once."
agents:
  inside: a test that timed out under load
---

Its calls go to the test hub over a real socket under the wire_weaver client's real-time timeout, so a busy host can
exceed it.
