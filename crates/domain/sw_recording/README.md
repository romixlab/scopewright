# sw_recording

The devices under the roles and what is recorded of them:

- `hub`: the devices found, the roles bound to them, and the `hub` area of the command API.
- `sources` and `readings`: what the devices serve, and `session.inputs` with their levels.
- `record` and `sound_take`: `capture.record` for streams, properties and sound cards. A recording goes on by itself
  once its device is back.
- `firmware`: the `firmware` area, which takes each device out of the session while it is updated.
- `keeper`: what is remembered of each device over restarts.

The modules depend one way. `streaming` is what a source streams over, and `state` what the process and its sessions keep:
the bench, the inputs, the takes and the timers. Neither asks the app. `host` holds the traits that hand the state out, and
every other module works through those. Of them `hub` stands below `sources`, `sources` below `record`, and `outside` above
`record`. A type that the process keeps goes into `state`, what works on it into the module of its job.

Layer `domain`, builds for wasm32 without the sound cards. It reaches the app through `RecordHost` and a session through
`RecordedSession`, the `firmware` area through `FirmwareHost`. `sw_commands` implements all three.
