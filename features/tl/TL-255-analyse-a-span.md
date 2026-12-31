---
id: TL-255
title: Analyse a span
status: done
summary: A right-click on a selection offers Analyse span with the analyses a track offers.
related: [TL-361]
code:
  - crates/domain/sw_jobs/src/analysis/span.rs
  - crates/domain/sw_jobs/src/heads.rs
  - crates/domain/sw_jobs/src/offers.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/span.rs
  - crates/ui/sw_timeline_ui/tests/it/span.rs
agents:
  area: analyse
  can: Run an analysis over a span of a track alone.
  reach: [session.analyses.start_span]
  words: [selection, range]
---

The result is a new lane over that span alone, its head naming the span. Hovering its i icon dims the source lane
outside the span, and the relation line has a colour of its own (eventfull's TL-260).

- Done: `session.analyses.start_span` starts a new lane over a span of session time; each part reads and shows its
  run over the span alone, and a lane keeps its span through new settings (`sw_jobs/src/analysis/span.rs`,
  `lane.rs`). The producer's settings hold the span, so the run's record and the recipe keep it; each info names its
  span. A head names it as the ruler reads (TL-361). The selection's menu offers Analyse
  span per track it covers, off where the span holds no run of it (`sw_jobs/src/offers.rs` `span_offers`,
  `sw_timeline_ui/src/analyse.rs` `span_actions`). Tests: `sw_commands_tests/tests/it/span.rs`, `sw_jobs/src/heads.rs`,
  `words.rs`, `sw_timeline_ui/tests/it/span.rs` with the snapshot `span_spectrogram_hover`.
