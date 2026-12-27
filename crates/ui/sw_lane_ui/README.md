# sw_lane_ui

Small lanes in a panel: a device's value over the last seconds, drawn as the timeline draws it (TL-379).

Layer `ui`, builds for wasm32. A panel makes a `PanelLane` each frame and shows it on the `LaneHost` of its device,
which it holds for as long as it is open. The values come from `sw_live`, the drawing from `eventfull_timeline`.

- `window`: the lanes of a window share one painter, and one reader for each project's live values.
- `panel`: what a panel's lanes keep between two frames, such as each lane's hand on the commands.
- `told`: what the commands are told of a lane, only when it changed.
- `words`: what a lane says when it shows nothing, or when something cannot be chosen.

A click on a recorded moment shows it on the timeline (`view.show_target`). The span and the scale a person or a command
chose are saved with the layout. Live values are never saved.
