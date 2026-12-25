# sw_track_reads

The reads of a session's tracks: what each is, pages of its items, one in full, its numbers, its samples, how it
grows.

Layer `domain`, builds for wasm32. A read asks a `TrackHost`, the session, for its tapes, its clock and where work that
takes long runs, and answers in the types of `sw_capture_api`. The tapes are locked only to find a track; the reading
itself holds no lock. `marks` leaves what could not be read in the app's log. Feature `test-support` gives tracks in
memory for the tests of what reads them.

`sw_commands` answers the reads of `capture` with this crate.
