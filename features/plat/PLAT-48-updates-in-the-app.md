---
id: PLAT-48
title: Updates in the app
status: done
summary: The top bar's build badge checks for updates, downloads and switches to them on its own thread, never delaying a frame.
code:
  - crates/product/scopewright/src/updates
  - crates/foundation/sw_settings/src/updates.rs
agents:
  area: project
  can: Check for a newer version of the app, download it, restart into it or go back to a kept one.
  reach: [updates.status, updates.check, updates.download, updates.pause, updates.resume, updates.switch, updates.follow, updates.restart]
  words: [update, upgrade, release, rollback, beta, nightly]
---

The updates live in the top bar's build badge (`crates/product/scopewright/src/updates/`), vhrd_egui's
`ve_update::UpdateBadge` (its CHR-60) over `ve_self_update`, which checks, downloads and switches on its own thread: no
network or a hanging server never delays a frame.

- The badge shows the running version and the channel; a mark once a newer release is installed. Beside it: a
  newer release's download with its speed, time left and Pause, its check and Restart. Its menu checks now, says
  what happens to the newest release, and switches between the kept releases. A dev build and a distribution's package (`SW_UPDATE_EXPLANATION` at build time) say so in the menu. The bottom
  bar has no update entry.
- The build embeds `deploy/release-keys/{release,backup}.pub` where both exist. Without them the menu's Check says
  why; the kept releases and switching still work.
- Restart asks first while a capture of any open session records. After a restart into another release the bottom
  bar's messages say "Updated to VERSION"; the release's trial ends once its window has drawn. Under a launcher that watches it
  Restart exits with the launcher's restart code, and the window's placement waits for the new process.
- On Windows the end of the trial also puts the release's launcher in place of `Scopewright.exe`. The launcher of
  0.31 and 0.32 cannot restart into an update (`os error 6`), so an update from them asks for one start by hand.
- The `[updates]` settings (`crates/foundation/sw_settings/src/updates.rs`) and their Settings page; the commands
  `updates.status`, `check`, `download`, `pause`, `resume`, `switch`, `follow` and `restart` act on the same updater.
- A switch takes effect at once, also during a download. One to an older release holds, across starts: newer
  releases are downloaded and offered, and installed only after `follow` or a switch to the newest. A download that
  stopped goes on where it was (vhrd_egui's CHR-71).
- An agent's `pause`, `resume`, `switch` and `follow` are `persist`: the built-in policy asks the person first.
- `just install` on Linux adds the local build as a new kept release, on trial (`scopewright self install --local`).
