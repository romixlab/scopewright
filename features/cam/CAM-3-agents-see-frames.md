---
id: CAM-3
title: An agent's leave to see frames
status: wip
summary: An agent gets no frame of a camera, in a picture, a film or data, until the person lets it see those of a project.
code:
  - crates/commands/sw_commands/src/camera.rs
  - crates/domain/sw_camera/src/track.rs
  - crates/commands/sw_commands/src/reaching.rs
  - crates/commands/sw_commands/src/working.rs
  - crates/commands/sw_pictures/src/pictures.rs
  - crates/domain/sw_areas/src/store.rs
  - crates/product/sw_scene_ui/src/pictures/cameras.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/camera.rs
  - crates/product/scopewright/tests/it/camera.rs
related: [CAM-1, CAM-2, CAM-4, AI-33, AI-34, PLAT-82]
agents:
  area: agents
  can: Ask the person once for each project to see the frames of its cameras.
  reach: [camera.see_frames, camera.sees_frames]
  words: [privacy, camera, permission]
---

- Done: `camera.see_frames` asks the person once for each project. The question says that an agent on a cloud model sends what
  it sees to the maker of that model. The yes holds for that project alone and is not kept for later ones.
- Done: without it, a camera's lane and view are blank in pictures of a tile, a lane, the window and an area, and in films. The
  answer names the spot, with the reason `Camera`.
- Done: `camera.sees_frames` tells an agent whether it may. When frames came and which are missing, it reads without asking.
- Done: the leave covers the frames on every way through the API. Without it `capture.item` gives no payload, exports and
  derived tables of the track are refused, and no script or program gets it. One place decides, by the kind of the track.
- The leave is for recorded cameras. The preview of an open one is of no project and stays blank (CAM-4).
- The project file on disk is outside of the leave: whoever may read the file has the frames in it.
