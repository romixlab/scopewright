# sw_program_testkit

An honest analysis as a program would hold it, for the tests of programs over tracks (DEC-7).

Layer `tests`. `Scale` reads samples of 16 bits and gives two tracks: the samples times the factor of its settings, and one
item over all it read. The program itself is `sw_test_tracks` of `sw_commands_tests`, which holds the bad analyses beside this
one: one crashes, one never answers, one sends too much. The settings and the items are here, as their definitions are read
from the root of a library.
