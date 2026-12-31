# sw_session

Projects, tapes and sessions: the sources of a session, the shared view, the Who track, the saved project file.

Layer `domain`. Done so far: `Tapes`, the tapes of one session. An act on hardware goes on the Who track of the
tape being recorded, or of a bench tape opened for it outside a recording. `Tapes::acts` reads them back by time
range and actor, with a limit. A tape is named `tape-N` until renamed, spans its recording, and leaves the session
with its run hidden in the store.

Comments and markers are user items of the project, put, changed and deleted by `Tapes` as entries of its project
track. An actor undoes and redoes its own entries, and anyone reverts any entry. `Tapes::take_back` reverts the entries
no save has sealed.

The decoders a project keeps attached are user items too (DEC-12): `Tapes::decoders_kept` reads them, and says which are left
out and why.

`View` is the shared view. An agent or a tool moves it only while the person follows it.

`Changes` is the log behind the session's change feed: the newest 4096 changes by position. Appends to one track fold
into one change per 250 ms.
