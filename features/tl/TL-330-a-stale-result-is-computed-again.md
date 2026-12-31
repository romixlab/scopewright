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
  - crates/domain/sw_jobs/src/analysis/run.rs
  - crates/contracts/sw_session_api/src/analyses.rs
  - crates/ui/sw_timeline_ui/src/lane_entries.rs
  - crates/ui/sw_timeline_ui/src/toasts.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/recompute.rs
  - crates/ui/sw_timeline_ui/tests/it/recompute.rs
agents:
  area: analyse
  can: Compute a stale result again after what it reads has changed.
  reach: [session.analyses.recompute]
  words: [stale, outdated]
---

A result is stale once what it was computed from changed: its input holds more than it read, or was replaced. eventfull's
status light says so, and which input it was.

- Done: "Compute again" in the light's card and in the lane's menu, for every kind of result; an agent calls the same
  command, `session.analyses.recompute`. The producer runs with the settings it was saved with, on the same lane.
- Done: a stale result that a lane reads is computed first, however far up; what reads a result computed again is
  computed after it. The command answers the job of the lane it was asked for.
- Done: the entry is off with its reason when nothing changed, or the input is still recorded or gone from its track.
  It is off too when another run lies over the input, or this version has no analysis that computed the lane.
- Done: no lane is lost. The old result shows, stale, until the new one holds something; a new one that is refused, fails
  or is cancelled before that leaves the old one. A toast and the lane's light then say why, and Compute again works on.
- Done: what reads a rate computed again begins with it and shows its old result until the new one holds something. What
  reads a stale rate is not stale itself, but its lane offers to compute both again.
- A result under another run stays stale: its input's own samples would be read again, with the same outcome.
- A result kept by hand (TL-242) is kept no more once computed again, as after a change of its settings.
