# sw_late_testkit

An events track of a store in memory, to which a test writes items and then late ones: items that start before a stretch
of the track that is closed. The store keeps those in a backfill run beside the run, and a reader has to show them in their
place all the same.

Layer `tests`. `LateTrack` is the track while it is written, `LateTrack::push_late` writes a late item and checks that it is
one, and `LateTrack::close` ends the run.
