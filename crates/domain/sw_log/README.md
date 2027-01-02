# sw_log

Device logs as a text track, defmt frames decoded with the firmware's table.

Layer `domain`. `log` is the model of the Log panel (LOG-1), `firmware` the file whose table reads the frames,
`lines` what the panel shows. A frame is decoded in three steps:

1. `table` holds the format strings of the file, taken apart by `layout`.
2. `decode` reads the values, each length checked.
3. `show` writes the text.

The file is found by the build id of the device (`build_id`), not on the web:

- `search` looks on this PC, at the places of WireWeaver's own tools and in their order: what `WW_ELF_PATH` names, the
  folders under `[elf] dirs` of `ww/config.toml`, the cache `ww/elf`. How many places and files it looks at and how
  much of a file it reads have limits, and what was left out is a `Problem`.
- `released` is the interface of a vendor's releases. Who implements it knows the products; only its `fetch` reaches the
  network.
- `opened` says where a file came from. `off_thread` runs either on a thread of its own.

Feature `test-support` adds `fixture`: a firmware file made in memory.
