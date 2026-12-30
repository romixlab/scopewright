# sw_exports_api

Export commands: the formats and their modules, what of a track or a table goes into which, a look at a file before, and its writing as a job.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_session_api`'s `SessionApi` mounts as
`session.exports`. Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded
size: every list has a named `_MAX`. Its commands fail with `SessionError` of `sw_api_types`, as the session's others do;
`ExportRefused` says why an export was refused.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
