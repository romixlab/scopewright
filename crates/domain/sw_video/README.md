# sw_video

Films of the app (PLAT-82) and of recorded time (PLAT-83), without a window: the clips and who may see one, the file a film
grows in, the disk it may fill, the sound that was heard, the voice from a microphone, single frames and sheets.

- `Clips` holds the clips. The app makes a film and tells the store through a `ClipTeller` how it stands.
- `Film` is the file: `NAME.part.mp4` while it is made, each second safe on the disk, `NAME.mp4` at its end.
- `DiskWatch` says when to ask the person about the room on the disk, and when a film must end.
- `ClipReader` reads a frame or a sheet out of a film.

Layer `domain`. `sw_commands` serves the commands over it, the app draws and films, `sw_video_ui` is the person's side.
