---
id: DATA-11
title: Settings of a project
status: wip
summary: A project keeps settings of its own, which stand over those of the person and are marked.
related: [PLAT-18]
agents:
  area: project
  can: Set settings that hold for one project alone, over those of the person.
  reach: [data.settings, data.set_setting]
  lacks: Only keys that a project may set count.
  words: [configuration, preferences]
---

Each setting says whether a project may have it (`sw_settings::project_keys`). A project's settings hold in its own session.
Each lies at the path `settings/<key>` as TOML: `data.settings`, `data.set_setting`, and the entries of the list. They stand
over the person's files and under the environment and the command line. A change is in use at once, and one undo takes it back.

- The Settings window has the page "This project" with a row for each setting a project may set. The others are named as the
  person's own.
- What a project holds beside those keys, or with a wrong value, is listed as ignored, with the reason, and can be removed.
- Export settings of an older version stay where they are and do not hold. "Bring them in", or `data.bring_in_old`, puts them at
  `settings/exports.groups`, in one step with the scripts of that version (SCR-1).
- Missing: `scopewright config show` with a project named.
