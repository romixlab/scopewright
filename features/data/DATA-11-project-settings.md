---
id: DATA-11
title: Settings of a project
status: done
summary: A project keeps settings of its own, which stand over those of the person and are marked.
related: [PLAT-18]
agents:
  area: project
  can: Set settings that hold for one project alone, over those of the person.
  reach: [data.settings, data.set_setting, scopewright config show]
  lacks: Only keys that a project may set count.
  words: [configuration, preferences]
---

Each setting says whether a project may have it (`sw_settings::project_keys`). A project's settings hold in its own session.
Each lies at the path `settings/<key>` as TOML: `data.settings`, `data.set_setting`, and the entries of the list. They stand
over the person's files and under the environment and the command line. A change is in use at once, and one undo takes it back.

- The Settings window has the page "This project" with a row for each setting a project may set. The others are named as the
  person's own.
- In the other pages, a row whose setting a project may set has the project's value below the person's own: a button sets it,
  its control changes it, "Take back" removes it, and a line says which of the two holds and why. Today these are the rows
  `timeline.spectrogram_levels`, `timeline.fold_lanes` and `timeline.folded_height`; the other keys have no row of their own.
- What a project holds beside those keys, or with a wrong value, is listed as ignored, with the reason, and can be removed.
- Export settings of an older version stay where they are and do not hold. "Bring them in", or `data.bring_in_old`, puts them at
  `settings/exports.groups`, in one step with the scripts of that version (SCR-1).
- `scopewright config show --project PATH|NAME` prints what holds in a project, each value with its origin. PATH is a file, read
  without the app and not written. NAME is a project open in the running app, `--window N` names the window. What the project
  holds and cannot set is a warning (`scopewright/src/export_cli/settings.rs`, `config.rs`).
