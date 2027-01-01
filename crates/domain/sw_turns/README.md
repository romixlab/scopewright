# sw_turns

How a track says an orientation, and how its thing stands at a time (TL-385).

Layer `domain`, builds for wasm32. `Convention::of` finds what the numbers of a track mean: the convention the project keeps for
it, else what their names say, as the lane of the track does. `Convention::at` reads the numbers in effect at a time and gives the
turn they say, since when they are in effect and when the next ones were due. It never gives an old turn where items are missing or
after the recording ended; it says which of these it is.

`putting` and `clearing` make the edits of the project that set and take away a convention, checked against the numbers the track has.
`told` and `kept` turn one into what the commands take, `session.orientations`, and back.

What a convention is, and how numbers become a turn, is `eventfull_orientation`'s. The numbers come from `sw_track_reads`, as the
joints of a robot do.
