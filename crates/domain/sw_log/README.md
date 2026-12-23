# sw_log

Device logs as a text track, defmt frames decoded with the firmware's table.

Layer `domain`. `log` is the model of the Log panel (LOG-1), `firmware` the file whose table reads the frames,
`lines` what the panel shows. A frame is decoded in three steps:

1. `table` holds the format strings of the file, taken apart by `layout`.
2. `decode` reads the values, each length checked.
3. `show` writes the text.

Feature `test-support` adds `fixture`: a firmware file made in memory.
