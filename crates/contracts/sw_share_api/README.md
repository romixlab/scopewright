# sw_share_api

Share commands: a link to a saved project started, answered and ended, and the link of another PC opened (SHR-1).

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `share`. Every
command of it is the person's alone: `sw_commands` refuses it to an agent or a script. `sw_share` does the work.

`LinkText` holds the secret of a link and prints blanked. Every list and text has a named `_MAX`.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
