# sw_live

The values the open panels follow now, on tracks of a store in memory that forgets,
so a panel draws them as the timeline draws a recorded track (REC-25).

Layer `domain`, builds for wasm32. `Live` is one store per open project, on its session's clock and bounded in bytes. Nothing in it
is ever saved. A panel has a `Feeder`, which gets each change the panel follows. `sw_lane_ui` draws the tracks.
