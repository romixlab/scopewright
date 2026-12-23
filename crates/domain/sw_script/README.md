# sw_script

Scripts without their language: the table of commands a script names, the rules of the check, the runs with their limits and output, and the host a script calls.

Layer `domain`, builds for wasm32, without egui and without the language itself (`sw_script_rhai`).

- `Table`: every command by its path, a device's from its own model: the check, completion and a run read the same one.
- `Host`: all a script can reach. `RunHost` serves a run over the command API, `FakeHost` a test.
- `Language`: what a language gives: the calls a text names, a run, an analysis, a decoder.
- `check`: the calls of a script with their effects, and what looks wrong.
- `Runs`: the runs of the process, each on a thread of its own; `Control` stops and pauses one.
- `Limits`: what one script may use. A script is untrusted input.
- `Store`: the scripts of a project and the edits of their texts.
