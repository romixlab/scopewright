# sw_import_labspec

Spectra from the `.ngs` files of LabSpec, the software of Raman spectrometers. It opens no file: a caller gives it bytes.

`read` gives a `Spectrum`:

- `x` and `y`: the curve, each axis with its name and unit.
- `settings`: laser, exposure, accumulations, grating, objective, filter, place of the stage, detector and more, each with the unit the file names. `fields` has every field of the file, also those without a meaning here.
- `history`: the measurement and each change after it, with its time in UTC and its settings.
- `table`: the curve as a table of `eventfull_dataset`, with every filled-in field as a condition: `Laser = 532 nm`.
- `tables`, `blocks` and `unknown`: the tables whole, blocks of unknown classes, and numbers whose meaning is not known.

Layer `formats`. No description of the format is public; the crate docs say what is known of it. A version, a kind or a number of axes that no known file has is an error that says what the file has there. Maps, series of spectra and curves of more than 16383 points are among them.

The file does not name the code page of its texts, so the caller chooses Windows-1252 or Windows-1251. `undecided` counts the bytes for which that matters. `letters` has the words the texts make in either page, and `Letters::page` the page they speak for, or none where they are too few.

Files may come from anyone. Each length and count is checked against the bytes left before memory is taken for it. A file has at most 4 MiB, and 64 blocks behind its curve.

The fuzz target is `labspec` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus. `tests/it/real.rs` compares each `.ngs` file of the folder in `SW_LABSPEC_FILES` with the `.txt` file beside it that LabSpec exported.
