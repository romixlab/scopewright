---
id: PLAT-44
title: A snapshot that follows the temp folder
status: bug
summary: "`tabs_comparison` (`tests/it/tabs.rs`) fails where the temp folder's path is longer than `/tmp`, as on Windows."
agents:
  inside: a fault of a test
---

The comparison file holds the compared projects' absolute paths, so the session's size in the status bar reads 5.7 KiB,
not 5.5 KiB.
