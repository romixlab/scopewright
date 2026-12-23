# sw_api

The command API root: every action a person, an agent or a script can take, one wire_weaver trait per area, each with
its effect.

Layer `contracts`. `ScopewrightApi` joins the seven areas (`session`, `capture`, `hub`, `view`, `layouts`, `library`,
`actors`) and mounts each connected device's own API under its role: `devices.pw0`. Every command carries its effect:
`read`, `edit`, `persist`, `actuate`, `job`, `destructive`.

`guide` is what an agent is told of all this: `guide/start.md` when its session opens, and a file per topic when it asks.
Each worked call there is a fenced `json` block, which `sw_mcp`'s tests run.

`SCOPEWRIGHT_API_BUNDLE` is the API's model as bytes; `ww_json` turns commands into JSON and back with it. A contract
crate: the working JSON Schema of every command is `schema/unreleased.json`. Its tests check that every command
survives a JSON round trip and that the snapshots match the model; `UPDATE_SNAPSHOTS=1` writes them. A release numbers
every contract's changed working snapshot (`just release-files`, `tests/it/release.rs`): `VERSION` + 1 and
`schema/v{VERSION}.json`.
