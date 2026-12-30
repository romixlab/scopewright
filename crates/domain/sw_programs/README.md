# sw_programs

The module programs of this PC for every contract (DATA-14): the folders they lie in, which of them the person allowed
and what for, the start and end of one.

Layer `domain`, builds for wasm32, where only the app's own modules are in use. `Programs` holds them; `in_use` gives
those of steps and readers, `ExportSide` is how the exports take theirs. Only the app's window allows a program, by a
`PersonsAct`, never a command, an agent or a script. `closed` says whether a path lies in one of the folders.

What the person allowed is one text, `export_modules/allowed.txt` in the app's folder, which older versions read and
write too. They knew exports alone. What else the person agreed to is a line of a program's entry that those versions
keep and grant nothing by (`src/agreed.rs`):

| line of an entry | the person was asked about |
|---|---|
| none | exports |
| `usb ffff:0001 refused` | reading files |
| `usb ffff:0002 refused` | working on tables |
| `usb ffff:0003 refused` | working on tracks |
