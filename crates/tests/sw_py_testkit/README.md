# sw_py_testkit

Small made projects for the tests of what reads a project without the app (SCR-11).

Layer `tests`. `write_all` writes one folder per case, each with a `made.wwt`: `whole`, `alone` without its folder of
files, `flipped` with a wrong byte in its samples, `cut` short as by a copy that stopped, and `written`, copied while a
run was still written. The program does the same for the Python tests: `cargo run -p sw_py_testkit -- FOLDER`.
