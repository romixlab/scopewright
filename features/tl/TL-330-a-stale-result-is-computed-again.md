---
id: TL-330
title: A stale result is computed again
status: done
summary: The card and the menu of a stale result's lane compute it again, with the settings it has and its stale inputs first.
related: [TL-244, TL-245, TL-300, AI-1]
code:
  - crates/domain/sw_jobs/src/recompute.rs
  - crates/domain/sw_jobs/src/analysis/replace.rs
  - crates/domain/sw_jobs/src/recipes.rs
  - crates/domain/sw_session/src/tapes.rs
  - crates/contracts/sw_session_api/src/analyses.rs
  - crates/ui/sw_timeline_ui/src/lane_entries.rs
  - crates/ui/sw_timeline_ui/src/toasts.rs
tests:
  - crates/domain/sw_commands/tests/it/recompute.rs
  - crates/ui/sw_timeline_ui/tests/it/recompute.rs
---

A result is stale once what it was computed from changed: eventfull's status light says so, and which input it was.

- Done: "Compute again" in the light's card and in the lane's menu, for every kind of result; an agent calls the same
  command, `session.analyses.recompute`. The producer runs with the settings it was saved with, on the same lane.
- Done: a stale result that a lane reads is computed first, however far up; what reads a result computed again is
  computed after it. The command answers the job of the lane it was asked for.
- Done: the entry is off with its reason when nothing changed, or the input is still recorded or gone from its track.
  It is off too when another run lies over the input, or this version has no analysis that computed the lane.
- Done: a stopped recording's run is closed first, as a save closes it. Its writer stays open until then, and a result
  of a run that could grow is stale.
- Done: no lane is lost. The old result shows, stale, until the new one holds something; a new one that is refused, fails
  or is cancelled before that leaves the old one. A toast and the lane's light then say why, and Compute again works on.
- Done: bursts or an operator over a rate computed again. eventfull adds the rate's track only with its first window, so
  they begin by themselves then. Where the settings let added runs wait, they stay stale and say why.
- A result under another run stays stale: its input's own samples would be read again, with the same outcome.
- A result kept by hand (TL-242) is kept no more once computed again, as after a change of its settings.
