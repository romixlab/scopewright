# sw_panels_api

Panel file commands: the panels of a project, what is wrong with one, what its parts show now, and a value set or a call made
by the part.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `panels`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size.

`set` and `press` are edits of their own. The item behind the part is then written or called as a second command of the same
caller, `devices.ROLE.ITEM`, so that item's own effects decide whether the person is asked. No command of this area allows a
panel what it sets: only the window asks the person for that.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
