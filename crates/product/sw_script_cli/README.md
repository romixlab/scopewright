# sw_script_cli

`scopewright script` (SCR-1): checks a script and tries it on the demo dongle, without a window.

Layer `product`. `Script` is the command line, and `run` carries it out in a session of its own in RAM, with the
pretend dongle and nothing of this PC. What a script prints goes to the writer for the output, everything else to the
one for the errors; with `--json` each event is one object a line. `told` writes a run down and chooses its exit code.
`time` reads a time such as `30s`, which `scopewright call --timeout` takes too.

The tests of the command as a program lie with the app, `crates/product/scopewright/tests/it/script_cli.rs`.
