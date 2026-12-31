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

## See the frames

Whether your pictures and films show what a camera saw:

```json
{"tool":"query","arguments":{"path":"camera.sees_frames"}}
```

Until the person allows it, a camera's lane and view are grey in all you take, and `blanked` says `Camera`; `capture.item`
gives an empty `payload`, and no export, derived table, script or program of yours gets the track. `camera.see_frames` asks them,
for this project until it closes. Call it only when the job needs the frames. If you run on a cloud model, what you see goes to
the maker of that model; the question tells them so. This version does not decode the pictures yet.
