---
id: AI-33
title: Pictures for agents
status: done
summary: An agent sees a tile, a lane or the window as the app draws it, with what is on it as text.
code:
  - crates/contracts/sw_picture_api
  - crates/contracts/sw_api_types/src/picture.rs
  - crates/commands/sw_pictures/src/pictures.rs
  - crates/faces/sw_mcp/src/pictures.rs
  - crates/product/sw_scene_ui/src/pictures.rs
  - crates/product/sw_scene_ui/src/pictures/develop.rs
  - crates/product/sw_scene_ui/src/pictures/alone.rs
  - crates/ui/sw_timeline_ui/src/portrait.rs
  - crates/ui/sw_export_ui/src/photo.rs
  - crates/product/sw_scene_ui/src/scene.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/pictures.rs
  - crates/faces/sw_mcp/tests/it/pictures.rs
  - crates/product/scopewright/tests/it/lasso.rs
  - crates/product/scopewright/tests/it/pictures_alone.rs
agents:
  area: views
  can: Take a picture of a tile, a lane, an XY view, a robot or the window, with its text.
  reach: [picture.tiles, picture.take, picture.window, picture.save]
  words: [screenshot, PNG, see]
---

- `picture.tiles` lists the open tiles with their numbers. `picture.take` gives the picture of a tile, a track's lane or an
  area the person drew (AI-34, PLAT-79), `picture.window` the whole window, `picture.private_tile` a tile the agent may not see by itself.
- The picture is a frame the app drew, read back from the GPU, never the desktop. A scale of 1 to 100 % makes it smaller.
- `picture.take` of a `Lane` draws any track of the caller's project over any span at a size asked; of an `Xy` two series
  with the playhead at a time; of a `Robot` a pose set at a time (FILE-36). All are drawn off screen: no view has to show them, and none moves. A track of another
  project is unknown to the caller.
- With it comes text: each widget's kind, name, value and rectangle; each timeline's range and cursor; each lane's track,
  items and lowest and highest values. A list cut at its limit says how many are left out.
- A hidden or closed tile answers why there is no picture. Taking one moves no view and no keyboard focus.
- An agent of a tile takes the tiles of every open project and its own terminal without asking. The window, another terminal
  and a tile of no project ask the person each time, or need a grant.
- Password fields, and what floats over a tile, are blanked. The answer names what is blanked.
- The lane and the view of a camera are blank for an agent until the person lets it see frames (CAM-3).
- No picture goes to a log or to the disk, but for `picture.save`, which asks and writes inside the project's folder alone.
- Over MCP the picture is image content with a limit of its own; its text is marked as data. A `batch` refuses pictures.
