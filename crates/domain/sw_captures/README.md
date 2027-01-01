# sw_captures

The captures of other logic analyzers on the timeline (FILE-39): the session files of sigrok and PulseView (`.sr`) and
what Saleae Logic 2 exports as raw data, Binary and CSV.

- `sigrok` reads version 2 of the session file: a ZIP file with a text about the channels and the samples in chunks.
- `saleae` reads both versions of the binary export, a file for each channel, and the CSV export.
- `zip` reads the list of files of a ZIP file, and unpacks one of them in steps of a stated size.
- `lane` writes the digital channels as one series of levels, the same as a logic analyzer of the app gives, and their
  names as marks. It is the one module to change when that series becomes banks of level changes.
- `add` puts both readers into a module of file readers.

Layer `domain`. A file is untrusted: each count, each length and the unpacked size has a limit. A cut or damaged file is
read as far as it goes, and what is not read is told with the reason. The fuzz target `captures` runs over the parsers,
and its corpus replays in the tests.

## Why it is so

- The formats are read by their public descriptions alone: the page "File format: Sigrok/v2" of the sigrok wiki, and the
  pages of Saleae's support site on the export formats. No code of sigrok is used, as its license is the GPL.
- The project file of Logic 2, `.sal`, has no public description. It is refused, and the refusal says which export works.
- Neither format holds the tables of protocol decoders in a documented form. A table that Logic 2 exports as CSV is
  read by the CSV reader of tables.
- The `zip` crate takes memory for as many files as a ZIP file claims, and wants to seek. The reader contract hands over
  pieces of a file and limits how much is asked for. So the list is read here, and `flate2` unpacks. The tests write
  their files with the `zip` crate.
- A digital export has the times of changes and no rate. The levels are laid on a grid, the rate of which is found from
  the times, and a rounding is told.
