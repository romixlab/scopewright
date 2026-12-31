---
id: TL-361
title: Another span for a result
status: done
summary: A result over a span says so, and its lane takes the whole track or the selection instead.
related: [TL-255, TL-330, AI-1]
code:
  - crates/domain/sw_jobs/src/respan.rs
  - crates/domain/sw_jobs/src/links.rs
  - crates/domain/sw_jobs/src/heads.rs
  - crates/domain/sw_jobs/src/words.rs
  - crates/contracts/sw_session_api/src/analyses.rs
  - crates/ui/sw_timeline_ui/src/spans.rs
  - crates/ui/sw_timeline_ui/src/facts.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/span.rs
  - crates/ui/sw_timeline_ui/tests/it/respan.rs
agents:
  area: analyse
  can: Let a result cover another span, or its whole track.
  reach: [session.analyses.set_span]
  words: [selection, range]
---

A result over a second of a long session was one thin line on an empty lane, and looked broken.

- Done: the head names the span as the ruler reads: "20:46:18.1, 1.26 s" while the ruler shows the time of day, else
  the session's time.
- Done: outside its span the lane says "Not computed", and the card there names the span the lane covers (eventfull's
  TL-363). A result over the whole track shows its input's gaps as before.
- Done: the lane's menu and that card offer Compute the whole track, Compute the selection and Show it. One that would
  change nothing is off with its reason.
- Done: `session.analyses.set_span` does the same for every kind of result, for an agent too. The lane keeps its track,
  settings, name, colours and place, and the old result shows until the new one does. The earlier span given again
  undoes it.
- Done: a lane says it is computing, and then that it is done, also when its span is out of view.
