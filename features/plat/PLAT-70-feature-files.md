---
id: PLAT-70
title: Feature files
status: done
summary: Each feature is a Markdown file under features/ with its status, summary, code, tests and media; FEATURES.md is their generated index.
code:
  - features
  - .gitattributes
agents:
  inside: how the features of the app are written down
---

`spl features split` turned the single FEATURES.md into one file per feature, one folder per area, and
`features/areas.toml` names the index's title, intro and areas in order. `spl check` holds the folder to spirit_level's
feature lints (R0001 to R0005), and `--fix` or `spl features index` writes the index. Clips in `features/media/` go
through Git LFS; no clips are made yet.
