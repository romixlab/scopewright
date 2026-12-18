# sw_api_types

Types every area of the command API shares: ids, session time, targets, selection, actors, policies, approvals, errors.

Layer `contracts`. The types every area of the command API shares, defined once here.

Ids and references: `SessionId`, `TrackRef`, `Role`, `SourceRef`, `Target`. Session time: `SessionTime`, `TimeRange`.
Also the selection and the view state, actors, policies, grants and approvals. Every area's error wraps `LookupError`
and `LimitError`.

A contract crate: the tests of `sw_api` write its working JSON Schema `schema/unreleased.json` from the API's model;
a release numbers it (`VERSION`, `schema/v{VERSION}.json`). `no_std` with `alloc`; the `std` feature adds the owned forms (`TargetOwned`).
