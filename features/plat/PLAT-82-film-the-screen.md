---
id: PLAT-82
title: Films of what the app shows
status: wip
summary: A person or an agent films a tile, a lane, the window or an area as an MP4 file, with data sound and voice.
code:
  - crates/contracts/sw_picture_api/src/video.rs
  - crates/domain/sw_video
  - crates/domain/sw_devices/src/sound/voice.rs
  - crates/domain/sw_commands/src/videos.rs
  - crates/ui/sw_video_ui
  - crates/product/scopewright/src/videos
tests:
  - crates/domain/sw_video/tests/it
  - crates/tests/sw_commands_tests/tests/it/videos.rs
---

- `picture.video.start` films what is on screen until `stop`, or until the length it was given. Without one there is no limit.
- The file is an MP4 with H.264 and AAC that browsers, phones and chat programs play. Each second is safe on the disk before the
  next one begins; after a crash the next start finishes the file.
- An agent films the tiles it may take a picture of, without asking. The window, another terminal and a tile of no project ask
  the person each time. Password fields, and tiles the agent may not see, are blank in every frame.
- The microphone is off by default. The person switches it on for one film and picks the card; an agent that wants it asks each
  time. Nothing listens before that. Voice and data are tracks of their own behind the mix.
- An agent looks at a film with `frame` and `sheet`; `file` gives the path to the one who does something with the file itself.
- A person sees every clip, an agent its own.
- Short of room, the disk is asked about once; at 1 GiB left a film ends and is kept.
- The outline, the name of who films and the stop button stay in sight for as long as it runs.
- Built: the contract, the clips and who sees them, the file, the watch over the disk. Not built: the app that films, the sound, the
  voice, the frames and sheets, the person's side; `start` and `stop` refuse with "no app here makes films".
