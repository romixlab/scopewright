---
id: CAM-3
title: An agent's leave to see frames
status: wip
summary: Cameras are blank in every picture and film an agent takes until the person lets it see the frames of a project.
code:
  - crates/domain/sw_commands/src/camera.rs
  - crates/domain/sw_commands/src/reaching.rs
  - crates/domain/sw_commands/src/working.rs
  - crates/domain/sw_pictures/src/pictures.rs
  - crates/domain/sw_areas/src/store.rs
  - crates/product/sw_scene_ui/src/pictures/cameras.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/camera.rs
  - crates/product/scopewright/tests/it/camera.rs
related: [CAM-1, CAM-2, AI-33, AI-34, PLAT-82]
agents:
  inside: no camera records yet, so there is no track of one to work on
---

- Done: `camera.see_frames` asks the person once for each project. The question says that an agent on a cloud model sends what
  it sees to the maker of that model. The yes holds for that project alone and is not kept for later ones.
- Done: without it, a camera's lane and view are blank in pictures of a tile, a lane, the window and an area, and in films. The
  answer names the spot, with the reason `Camera`.
- Done: `camera.sees_frames` tells an agent whether it may. When frames came and which are missing, it reads without asking.
- Open: the leave covers pictures and films. `capture.item` gives the first bytes of a packet, and exports, scripts and the
  project's file hold all of them; an agent that may read those reaches the compressed frames.
