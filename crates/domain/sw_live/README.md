# sw_live

The values the open panels follow now, on tracks of a store in memory that forgets,
so a panel draws them as the timeline draws a recorded track (REC-25).

Layer `domain`, builds for wasm32. `Live` is one store per open project, on its session's clock and bounded in bytes. Nothing in it
is ever saved. A panel has a `Feeder`, which gets each change the panel follows. `sw_lane_ui` draws the tracks.

- A value stands at its device's time, placed on the session's clock by the values themselves: the one with the shortest
  way says where the device's clock stands. Without a time it stands at its arrival.
- Samples are thinned to one per `every` of the panel that writes the item. Of several panels the one with the shortest
  time writes.
- A lost link, lost updates and a restart of the device leave a gap. What the store forgets leaves none.
- A property that the device sends after a change alone holds while the link is up: `Feeder::hold` tells the readers of its
  track, each 100 ms at most. A gap starts where the value was known last.
- `Feeder::put` takes values the panel makes itself: a power, the level of a pin, a reading in its own unit. The API in
  `own` describes them.
