# sw_clip

The clip of a time span: what of a session's tracks goes in, and its copy onto a run of its own.

Layer `commands`. The command that saves a span calls it. It reads the tracks through `sw_track_reads::TrackHost`, and its
caller begins the run and joins it to a tape: the crate knows neither the process nor who may call.
