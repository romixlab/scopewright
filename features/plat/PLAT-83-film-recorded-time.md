---
id: PLAT-83
title: Films drawn from recorded time
status: done
summary: A stretch of a lane or of an XY view is drawn frame by frame off screen as an MP4 file, at any speed.
code:
  - crates/contracts/sw_picture_api/src/video.rs
  - crates/product/sw_scene_ui/src/videos/render.rs
  - crates/ui/sw_export_ui/src/film.rs
tests:
  - crates/product/scopewright/tests/it/video_render.rs
agents:
  area: views
  can: Draw a recorded stretch of a lane or an XY view as an MP4 film, faster or slower.
  reach: [picture.video.render, picture.video.wait, picture.video.save]
  lacks: Only a film at the speed of the recording has sound.
  words: [video, slow motion, time lapse, animation]
---

- `picture.video.render` draws a lane, two series against each other or a robot (FILE-36) while the playhead moves over a span. No view moves for it.
- Each frame is at its exact time, however slow the PC is. The speed is up to 1000 times faster or slower than recorded; only a
  film at the speed of the recording has a sound.
- It is a job: `session.jobs` tells how far it is and cancels it. One is drawn at a time and 4 wait. A cancelled one leaves no file.
- A person starts it from the export window, as the kind "Video".
