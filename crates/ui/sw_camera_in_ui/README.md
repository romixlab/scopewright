# sw_camera_in_ui

What a camera adds to the Record panel (CAM-4).

- `CameraParts`: the panel's part for cameras. The row has Preview, the picture, the size an hour, and what is wrong in plain
  words: too dark, in use, no access. Set up has the size, the rate, a fixed exposure and "Keep the frame rate".
- `OpenCameras`: the bottom bar's entry while a camera is open, its name and the button that closes it.

Every change is a command of `sw_api`. The picture alone comes from `sw_commands` in the process, for the person's window: no
command gives it, so no agent gets it.

Layer `ui`.
