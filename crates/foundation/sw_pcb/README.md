# sw_pcb

Pictures of circuit boards for any device: a board snapshot from KiCad and the small file that names its parts, pins and nets, read into one picture in millimetres.

`read` takes the texts of two files and gives a `Picture`:

- `NAME.board.toml`, the snapshot that `vz board pull --nets --detail LAYER` writes from a board file. It is never edited. A snapshot without nets or details is read too.
- `NAME.picture.toml`, written by hand, may be left out. It says from which side the board is seen and how it is turned, which parts stand out, and what each pin or net is called, carries and depends on. The crate docs show every key.

What comes out is ready to be drawn: the edge, the holes, the small parts as boxes, and the parts that stand out with outline, line work and pins. A part that sits on a mounting hole is left out, so only the hole is drawn. Without the second file every connector stands out under its reference.

Both files may come from anyone. Each has a limit on its size, and on its parts, pads, shapes and corners. An error names the file, the line and what is wrong, also for a name that the board does not have.

The crate opens no file and draws nothing; `sw_pcb_ui` draws a `Picture`. The fuzz target is `board` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus.

Layer `foundation`.
