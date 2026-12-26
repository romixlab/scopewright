# sw_readers

The readers of files that come with the app: CSV and LabSpec .ngs, each behind the reader contract.

`built_in` gives the module `tech.vhrd.scopewright-readers`. `sw_import_csv` and `sw_import_labspec` read the bytes; this crate gives them settings, says what a file holds and what of it is left out.

Layer `domain`. A reader opens no file: it asks for bytes at an offset. The app runs it in a process of its own, on Linux without files.
