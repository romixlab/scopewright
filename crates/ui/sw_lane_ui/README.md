# sw_lane_ui

Small lanes in a panel: a device's value over the last seconds, drawn as the timeline draws it (TL-379).

Layer `ui`, builds for wasm32. A panel makes a `PanelLane` each frame and shows it on the `LaneHost` of its device.
The lanes of a window share one reader and one painter. The values come from `sw_live`, the drawing from `eventfull_timeline`.
