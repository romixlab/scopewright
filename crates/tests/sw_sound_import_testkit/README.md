# sw_sound_import_testkit

Sound files on a track of a store, taken in as the app takes them, for the tests of what reads a sound track back (FILE-2).

Layer `tests`. `look` asks the app's reader what a file holds. `take_in` has it write the samples on a run with a clock of its
own, by the same reader, feed and writer as the app, and shows them. A test gives the importer: `Importer::in_place`, as it has
no worker beside it.

The tests of `sw_sound` that read such a track back are here (`tests/it`), so `sw_sound` needs no kit that needs `sw_sound`.
