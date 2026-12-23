# sw_script_api

Script commands: the scripts of a project, their check, their runs and what a run printed.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `scripts`.
A script is a text in Rhai: a program that calls commands, an analysis or a decoder. Nothing here starts one by itself;
a run needs a call of `run`. `sw_script` does the work and `sw_script_rhai` runs the language.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
