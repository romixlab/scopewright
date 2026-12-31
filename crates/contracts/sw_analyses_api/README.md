# sw_analyses_api

Analysis commands: spectrograms, bursts, rates, filters, heat maps, operators, scripts, programs and packet lanes over the tracks of a session.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_session_api`'s `SessionApi` mounts as
`session.analyses`. Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded
size: every list has a named `_MAX`. Its commands fail with `SessionError` of `sw_api_types`, as the session's others do.

A module per kind holds its settings and what `list` tells of a result; `AnalysisSettings` and `AnalysisInfo` are the kinds
together, and `AnalysesByKind` takes a list apart by kind.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
