# sw_logic_commands

The logic analyzer over the command API (`session.logic`): a capture as a job, from arming the device to its lane.

Layer `commands`, builds for wasm32, no egui. `sw_logic` holds what needs no device.

- `capabilities` and `sources_with` say what the analyzers can do and where they are; the latter finds the buses of
  `session.spi` too.
- `capture` checks the settings, arms the analyzer and answers with the job (LA-1). A refusal of the device is the answer
  of the command.
- The job looks at the state of the analyzer every 50 ms, then reads the samples out onto a run that nothing shows.
  `finish_import` shows it as one entry of the caller, which an undo takes back. A cancel aborts the device.
- `stream` is not written yet and says so (LA-2).
- `InUse` holds the analyzers that take a capture: one at a time each.

`LogicHost` and `LogicSession` are what the crate needs of the app that serves it.
