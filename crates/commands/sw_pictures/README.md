# sw_pictures

The `picture` and `picture.video` areas of the command API: pictures and films of what the app shows, and films of
recorded time. It decides who may see what, waits for the app, and writes a picture or a film where its caller may write.

- `Photographer` and `Videographer` are what the app gives to take pictures and to make films. `Studio` holds them, the
  clips and the films being made. A film ends with the connection and the project of its call.
- A film with a voice waits until the person picks a microphone.
- `lane_sounds` gives the lanes of the open projects as the sound of a film.

`sw_video` owns the clips and their files, `sw_tiling` says which tile a caller sees, and `sw_areas` keeps the areas a
person drew.

Layer `commands`, builds for wasm32, where nothing is written and no lane is heard. It reaches the app through
`PictureHost` and a session through `PicturedSession`. `sw_commands` implements both.
