# sw_track_reads

The reads of a session's tracks: what each is, pages of its items, one in full, its numbers, its samples, how it
grows.

Layer `domain`, builds for wasm32. A read asks a `TrackHost`, the session, for its tapes, its clock and where work that
takes long runs, and answers in the types of `sw_capture_api`. The tapes are locked only to find a track; the reading
itself holds no lock. `marks` leaves what could not be read in the app's log. Feature `test-support` gives tracks in
memory for the tests of what reads them.

`numbers_at` reads the numbers that many sources say at one time, each with its unit, when it began and how far its clock may be
off. `sw_poses` takes the values of a robot's joints from it. `numbers_over` reads every number of every device over a range, a
track with many items in even steps, for a look at which of them moved (FILE-33). `numbers_in` reads them of one recording alone,
`runs_of` lists the recordings that hold such sources, and `steps_of` gives every value they took in a range, up to a limit.
`numbers_of_tracks_at` reads tracks at many times at once, and `extents_of` says over which times a track has items: what
`sw_turns` looks for the convention of an orientation with (TL-386).

`sw_commands` answers the reads of `capture` with this crate.
