# sw_session

Projects, tapes and sessions: the sources of a session, the shared view, the Who track, the saved project file.

Layer `domain`. Done so far: `Tapes`, the tapes of one session. An act on hardware goes on the Who track of the
tape being recorded, or of a bench tape opened for it outside a recording. `Tapes::acts` reads them back by time
range and actor, with a limit. A tape is named `tape-N` until renamed, spans its recording, and leaves the session
with its run hidden in the store.

`Changes` is the log behind the session's change feed: the newest 4096 changes by position. Appends to one track fold
into one change per 250 ms.
