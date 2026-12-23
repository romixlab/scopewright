# sw_log

Device logs as a text track, defmt frames decoded with the firmware's table.

Layer `domain`. `log` is the model of the Log panel (LOG-1), `firmware` the file whose table reads the frames,
`lines` what the panel shows. Feature `test-support` adds `fixture`: a firmware file made in memory.
