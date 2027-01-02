---
id: PLAT-82
title: Films of what the app shows
status: done
summary: A person or an agent films a tile, a lane, the window or an area as an MP4 file, with data sound and voice.
code:
  - crates/contracts/sw_picture_api/src/video.rs
  - crates/domain/sw_video
  - crates/domain/sw_devices/src/sound/voice.rs
  - crates/commands/sw_pictures/src/videos.rs
  - crates/commands/sw_pictures/src/voices_wanted.rs
  - crates/commands/sw_pictures/src/lane_sounds.rs
  - crates/foundation/sw_settings/src/video.rs
  - crates/faces/sw_mcp/src/pictures.rs
  - crates/ui/sw_video_ui
  - crates/product/sw_scene_ui/src/videos
  - crates/product/scopewright/src/window/films.rs
tests:
  - crates/domain/sw_video/tests/it
  - crates/tests/sw_commands_tests/tests/it/videos.rs
  - crates/tests/sw_commands_tests/tests/it/newcomer.rs
  - crates/product/scopewright/tests/it/video_live.rs
  - crates/product/scopewright/tests/it/video_private.rs
  - crates/product/scopewright/tests/it/video_floats.rs
  - crates/product/scopewright/tests/it/video_voice.rs
agents:
  area: views
  can: Film a lane, a tile, an area or the whole window as an MP4 file, with sound.
  reach: [picture.video]
  lacks: The whole window films without the person's voice.
  words: [video, screen recording, clip, microphone]
---

- `picture.video.start` films what is on screen until `stop`, or until the length it was given. Without one there is no limit.
- The file is an MP4 with H.264 and AAC that browsers, phones and chat programs play. Each second is safe on the disk before the
  next one begins; after a crash the next start finishes the file.
- An agent films the tiles it may take a picture of, without asking. The window, another terminal and a tile of no project ask
  the person each time. Password fields, and tiles the agent may not see, are blank in every frame. So is what such a
  tile floats beyond itself, as a link card or a menu, and while one is in the window also every floating part that no tile owns.
  The lane and the view of a camera are blank too until the person lets the agent see frames (CAM-3).
- A film begins and goes on only while the very caller who asked for it is connected.
- The microphone is off by default. The person switches it on for one film and picks the card; an agent that wants it asks each
  time. Nothing listens before that. Voice and data are tracks of their own behind the mix.
- An agent looks at a film with `frame` and `sheet`; `file` gives the path to the one who does something with the file itself.
- A person sees every clip, an agent its own.
- Short of room, the disk is asked about once; at 1 GiB left a film ends and is kept.
- The outline, the name of who films and the stop button stay in sight for as long as it runs. In a narrow window the
  rest of the bottom bar folds first; then the words give way, never the button.
- The film tool is the last of the drawing tools of every window, with the key Alt+5. The settings `video` keep its frame rate, pointer,
  sound and card, never that the microphone was on.
- As the app closes, the films that run are finished, and those of agents that nobody asked for are removed.
- Limit: what a tile only paints over its neighbour, without a floating area, is not told apart (vhrd_egui PIC-7).
- Not built: a voice on a film of the whole window; "This window" is off while the microphone is on.
