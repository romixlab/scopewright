# sw_api

The command API root: every action a person, an agent or a script can take, one wire_weaver trait per area, each with
its effect.

Layer `contracts`. `ScopewrightApi` joins the seven areas (`session`, `capture`, `hub`, `view`, `layouts`, `library`,
`actors`) and mounts each connected device's own API under its role: `devices.PW-1`. Every command carries its effect:
`read`, `edit`, `persist`, `actuate`, `job`, `destructive`.

`SCOPEWRIGHT_API_BUNDLE` is the API's model as bytes; `ww_json` turns commands into JSON and back with it. A contract
crate: `VERSION` and the JSON Schema of every command in `schema/v{VERSION}.json`. Its tests check that every command
survives a JSON round trip and that the snapshots match the model; `UPDATE_SNAPSHOTS=1` writes them.
