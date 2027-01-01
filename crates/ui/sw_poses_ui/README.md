# sw_poses_ui

The Robot view shows a robot of the project in the pose of the playhead, with the list of its joints. The crate also holds
the import window of a robot or a mesh.

Layer `ui`. The view is a widget of the kind `robot`, opened on a pose set, `files/poses/NAME.kdl`. It changes the set
through the `poses` commands, so an agent does the same. The shapes and the places of the parts come from `sw_poses` in this
process, read off the window's thread. Drawing, camera and picking are `ve_view3d`'s.

| Module | Holds |
|---|---|
| `widget` | The view in a tile: its kind, what a layout saves |
| `panel` | A frame of the view: the head, the robot, the list, the foot |
| `model` | The playhead followed, the set and the pose read, the changes asked for |
| `scene` | The shapes of the robot as meshes, coarse over the limit of a tile, and the places of the parts |
| `rows` | What is said of each joint |
| `joints` | The list of the joints |
| `binding` | The form that binds a joint to a track |
| `picking` | What of the project is selected, and the clicks that select it |
| `setpoint` | The form that gives a joint its setpoint |
| `ghosts` | The second robot: what the measured one is compared with, its pose, its parts |
| `legend` | Which robot is which, the worst joint, the buttons to the largest error |
| `worst` | The search for the largest error |
| `portrait` | The robot drawn on no screen, for pictures and films, with a lane below it |
| `export` | What the export window gets of the view |
| `row` | The robot as small pictures: their thread, their limit, the lane of the timeline |
| `offers` | The tracks a joint can be bound to |
| `wizard` | The wizard that finds the track, sign, ratio and zero of a joint from a move, with its ghost |
| `words` | Values, ages and reasons in words |
| `import` | The window that asks before a robot or a mesh is taken in |
| `putting` | The files of an import put into the project |
