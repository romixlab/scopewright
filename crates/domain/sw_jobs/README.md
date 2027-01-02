# sw_jobs

A session's jobs: long commands run in the background, their progress and limits, and the analyses of tracks run as
jobs.

Layer `domain`, builds for wasm32. `Jobs` lists a session's running jobs and those that ended last, at most
`JOBS_MAX`. The analyses each read one track and write a result run of their own, shown over it while it grows: the
spectrogram of a sound track (TL-10), the bursts of a series track (TL-15) the rate of an events track (TL-17)
and the operators on series: each channel of several as a track of its own, or a track computed of one series or two (TL-283). The spectrogram is native only. The eventfull
producers that write the bursts, the rate, the filter, the heat map and the operators come from `sw_producers`; the timeline asks them which runs are such results.

A job sees its session through the `Host` trait: its tapes, which store they are in, where background work runs and
how a change is announced. `sw_commands` implements it for its sessions and calls the analyses from the `session`
commands.
