---
id: AI-21
title: Analyses offers
status: done
summary: "`session.analyses.offers(track)` answers exactly the entries a track's lane menu offers, so an agent sees what a person sees."
code:
  - crates/domain/sw_jobs/src/offers.rs
  - crates/contracts/sw_session_api/src/analyses.rs
  - crates/domain/sw_commands/src/session/analyses.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/analyses.rs
related: [AI-22]
agents:
  area: analyse
  can: Ask what a lane offers to analyse, as its menu shows it.
  reach: [session.analyses.offers]
  words: [lane menu]
---

`session.analyses.offers(track)` answers the exact entries a track's lane menu offers: its own settings and Remove where
it holds a result, and Analyse ▸ Spectrogram, Bursts, Table and Histogram where the track takes them.

- Done: the menu's logic moved out of `sw_timeline_ui` into `sw_jobs::offers`, pure and UI-independent
  (`sw_jobs/src/offers.rs`, `bursts.rs`, `rate.rs`, `spectrogram.rs`); the panel and the command both call it.
- Done: the wire type `AnalysisOffer` and the command sit in `sw_session_api/src/analyses.rs` and
  `sw_commands/src/session/analyses.rs`; `capture.analyses` moved there (AI-22).
- Test: `sw_commands_tests/tests/it/analyses.rs` proves a sound track's answer equals what `sw_jobs::offers::of` gives
  the lane menu.
