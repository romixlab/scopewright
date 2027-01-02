---
id: AI-35
title: Find what is meant
status: done
summary: An agent gets the tracks, time and items that a person selected, a link leads to or a lane's name means.
code:
  - crates/contracts/sw_capture_api/src/lib.rs
  - crates/commands/sw_links/src/found.rs
  - crates/commands/sw_links/src/led.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/finding.rs
agents:
  area: read
  can: Find the tracks, time and items that a selection, a link or a name means.
  reach: [capture.find]
  words: [this one here, selected]
---

- `capture.find` takes `Selected`, `{"Link":12}` for `sw:12`, or `{"Named":"pw0 current"}`.
- `Named` finds the tracks whose name, device role and path together hold every word, in any case.
- It answers with the tracks as `capture.tracks` tells them, the time range, and the items by their places, so the other
  reads take each as it is. A read of the range holds the items.
- Nothing selected and no such name are an empty answer, not an error. An unknown link is an error, and so is one whose
  target is gone.
- At most 64 tracks and 64 items are listed. `cut` says that more was meant, or that something meant is gone.
- Tracks and items of a compared project (PLAT-32) are left out and told as `cut`: the reads do not reach them.
