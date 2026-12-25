# sw_import_csv

CSV and other separated text into columns of numbers, dates and text. It opens no file: a caller gives it bytes.

1. `guess` looks at the first bytes of a file and says how they read: separator, head, units, and what each column holds, each with its reason.
2. `preview` shows the first rows under those choices, as a person corrects them.
3. `Reader` reads the whole file in pieces of any size and gives its rows as blocks of columns, then a report of what was missing or refused.

Layer `domain`. It reads UTF-8. The other encodings of `Encoding` are refused with an error that names them (FILE-1).
