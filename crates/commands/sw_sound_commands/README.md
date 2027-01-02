# sw_sound_commands

Sound files taken into a session: found by path, read as a job onto a tape of their own or an earlier file's track, dated,
and taken out again.

Layer `commands`. The functions behind `session.tapes.open_sound`, `open_file`, `open_file_onto`, `file_time`, `onto_tracks`
and `remove_file_run` work over a `SoundHost`, the trait through which they reach the app that serves them. `sw_commands`
implements that trait and calls them behind its gate. An agent's path is confined to its reach here, as the file is found.
