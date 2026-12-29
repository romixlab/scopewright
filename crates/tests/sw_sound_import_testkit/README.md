# sw_sound_import_testkit

Sound files on a track of a store, taken in as the app takes them, for the tests of what reads a sound track back (FILE-2).

Layer `tests`. `look` asks the app's reader what a file holds. `take_in` has it write the samples on a run with a clock of its
own, by the same reader, feed and writer as the app, and shows them. The reader runs in place, as a test has no worker
beside it.
