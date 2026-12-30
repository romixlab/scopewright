# sw_pipelines

Runs a decoder or an analysis of a program on one track of a session: what it takes, its settings, the job and the run it
writes.

Layer `domain`. `sources` gives those of the modules in use to `sw_jobs`, which lists and starts them. A program is given one
track, or a copy of a part of one, and nothing else of the project. What it sends goes into a run of its own, within the room
of the session. A program that crashes or hangs is started again a few times, then its job fails with a reason.
