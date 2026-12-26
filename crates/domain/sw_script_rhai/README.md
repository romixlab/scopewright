# sw_script_rhai

Scripts in Rhai, compiled to bytecode: programs, analyses and decoders; the only crate that knows the language.

Layer `domain`. `Rhai` is its one public type: the `Language` the app gives to `sw_commands`.

The engine is that of `sw_script_engine`; this crate adds what a script reaches in the app. It has no files, no network, no modules, no `eval` and no clock of its own. All a script reaches goes through
the `Host` of `sw_script`. Every engine is made with the `Limits` it is given; none runs without them. The memory of a
whole script is not among what it checks: `sw_script_process` runs it in a process that the system holds to that.
