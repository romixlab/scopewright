---
id: TL-388
title: Groups of bursts
status: wip
summary: A lane under a bursts lane shows each burst with its decay time and ring frequency, coloured by the group of bursts it is like.
code:
  - crates/foundation/sw_burst_maths/src
  - crates/contracts/sw_items/src/burst_group.rs
  - crates/contracts/sw_analyses_api/src/burst_groups.rs
  - crates/domain/sw_producers/src/burst_groups
  - crates/domain/sw_jobs/src/burst_groups.rs
  - crates/domain/sw_jobs/src/describe_group.rs
  - crates/ui/sw_timeline_ui/src/burst_groups.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/burst_groups.rs
  - crates/foundation/sw_burst_maths/tests/it
related: [TL-15, DATA-27]
agents:
  area: analyse
  can: "Measure the decay and ring of each found burst, and colour bursts that are alike by group."
  reach: [session.analyses.start#BurstGroups]
  lacks: "The bursts of a live recording get groups once it ends, and each recording is grouped on its own."
  words: [tau, ring-down, cluster, similar, time constant]
---

- Done: the menu of a bursts lane offers Analyse ▸ Groups of bursts. A job reads the signal under each burst again and
  writes a lane with its length, peak, rise, energy, decay time and error, quality of the fit, ring frequency and spacing.
- Done: the decay is `a·exp(-t/tau)` fitted to the envelope after the peak, with a second exponential where asked for and
  clearly there. A burst that does not decay has no decay time; the field `no decay` says why.
- Done: the lane's menu chooses what the bursts are compared by (sizes, shape or both), the number of groups or a proposed
  one, the smallest group and the farthest distance. A change measures them again.
- Done: the group is the class of the burst, which colours it on the lane, and a field with a number, for tables and charts.
  A burst that is like no others has no group and no distance. Group 1 is the largest.
- Done: the same data gives the same groups on every PC: the functions come from libm, and the order is fixed.
- Left: groups over all recordings of a lane. Each recording is grouped on its own, so group 1 of two may differ.
- Left: the ring of a complex signal. Its magnitude is read, which shows the decay alone.
- Left: groups while a recording runs. They need all bursts, so they come when it ends.
