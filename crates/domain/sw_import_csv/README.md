# sw_import_csv

CSV and other separated text into columns of numbers, dates and text. It opens no file: a caller gives it bytes.

1. `guess` looks at the first bytes of a file and says how they read: separator, head, units, and what each column holds, each with its reason, how sure it is, and the other reading where two fit. `guess_with` does so beside choices that are made already.
2. `preview` shows the first rows under those choices, as a person corrects them.
3. `Reader` reads the whole file in pieces of any size and gives its rows as blocks of columns, then a report of what was missing or refused.

Layer `domain`. It reads UTF-8, UTF-16 in both byte orders and Windows-1252. A byte that is no text in the encoding becomes the replacement character and is counted in the report.

Files may come from anyone, so memory is bounded: a line has at most 1 MiB, a table 4096 columns, a sample 1 MiB, and a block of rows 262144 cells.

A date without a zone stays without one unless the choices name the clock; the report counts such dates.

The fuzz target is `csv` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus.
