# sw_script_process

A process per run of a script: the app's side, which starts it and trusts nothing it says, and the side of the process,
which runs any language.

Layer `domain`. The two sides speak the messages of `sw_link::script`.

- `Processes` is the app's side: a `Language` whose every run, analysis and decoder gets a process of its own. It checks
  what the process sends, and ends one that does not obey. A process that dies is a fault of its run, never of the app.
- `serve` is the side of the process. It holds itself to its memory, then runs the script with a `Language` such as
  `sw_script_rhai::Rhai`. A step of the script asks only flags in the process.

`sw_process` starts, limits, confines and ends the process; it knows no scripts. The program is `sw_worker script`.
