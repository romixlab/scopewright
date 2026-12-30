# sw_commands

Implements the command API: checks each call against the caller's policy, dispatches to the domain crates, logs
acts on hardware per actor.

Layer `domain`. `Commands` implements the root of `sw_api`; `Commands::served` wraps it behind its `Gate` as
`Served`, the form every caller reaches:

- The gate asks `sw_actors` about each call. It passes the caller's connection, the device's role, the dotted
  path, the arguments as JSON text and the effects from the API's model. A call without known effects counts as
  destructive.
- An allowed call runs at once. An asked call waits on an approval until a person answers, the approval expires
  or the caller gives up. An approved call runs on the approver's authority (the principal the device sees).
- A device is mounted under a role (`Commands::mount`, or `hub.connect` through the hub port of `use_hub`) and
  reached as `devices.<role>`, an API loaded in a mount slot of it as `devices.<role>.<slot>`. Each call on it that
  acts on hardware or beyond lands on the Who track as an act. The act names who called, who approved, what let it run
  and how it ended. A refused or expired call lands there too.
- Each area notes what its commands changed, and `session.history.changes` streams it: the kind of change, never the
  data. A caller resumes from its cursor; one that missed more than the session keeps gets a gap and reads everything
  again.
- `actors`, `view`, `layouts` and `hub` are served here, and `session` and `capture` in part. What is not served
  answers `unimplemented` (AI-7).

The clock is a `Clock` the caller passes in, so tests run on paused time.
