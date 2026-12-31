# Cameras

A camera is a track of compressed frames, one item a frame. When frames came and which are missing you read without asking.
What they show is private: the person says yes once for each project.

1. `capture.tracks` lists the tracks; `capture.items` on a camera's track tells each frame's time, size and type. A
   place without a frame is a gap: the camera lost some, or did not record.
2. `camera.frame` gives the frame at a time, or at the playhead without `at`, and when the frames beside it began. Its
   `frame` is null where the camera has none.

```text
{"path":"camera.frame","args":{"track":"TRACK","at":null}}
```

3. `camera.step` with `Back` or `Forward` moves the playhead one frame, `camera.jump` to the start of the frame it stands in.
   Both move it only while the person follows you, else they answer `NotFollowed`. In a gap `jump` answers `NoFrameHere`.

```text
{"path":"camera.step","args":{"track":"TRACK","way":"Forward"}}
```

4. `camera.open` shows the person the Camera view on the track: the frame at the playhead, its number and time. The time of a frame
   is when it came. The light was seen a little earlier, by a delay that is not measured.

## Record a camera

The cameras of the PC, how each stands and why one is off. This opens none:

```json
{"tool":"query","arguments":{"path":"camera.inputs"}}
```

`capture.record` with the source of a camera records it beside the other sources you name. Name it: a recording of
everything takes no camera. ROLE is from `camera.inputs`.

```text
{"path":"capture.record","args":{"spec":{"sources":[{"role":"ROLE","path":"camera"},{"role":"pw0","path":"plug.current"}],"onto":"Gathering"}}}
```

- The person is asked each time you open a camera, with `camera.ask_offers`, `camera.preview` or `capture.record`. No
  earlier yes counts, so ask once for the whole job.
- `camera.ask_offers` tells the sizes and rates; `camera.set_up` chooses them, a fixed exposure too, for the next opening.
- `camera.preview` shows the picture to the person. It is blank in all you take, also after `camera.see_frames`. `camera.close` ends preview and recording.
- `is_dark` means that the camera takes fewer frames as the light is dim. `lost` counts the frames that did not come.
- An hour takes `second` × 3600 bytes, measured while the camera was open. At the space the disk is to keep free the
  camera stops, and the signals go on.

## See the frames

Whether your pictures and films show what a camera saw:

```json
{"tool":"query","arguments":{"path":"camera.sees_frames"}}
```

Until the person allows it, a camera's lane and view are grey in all you take, and `blanked` says `Camera`; `capture.item`
gives an empty `payload`, and no export, derived table, script or program of yours gets the track. `camera.see_frames` asks them,
for this project until it closes. Call it only when the job needs the frames. If you run on a cloud model, what you see goes to
the maker of that model; the question tells them so. This version does not decode the pictures yet.
