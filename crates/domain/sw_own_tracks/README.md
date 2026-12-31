# sw_own_tracks

Puts the values of a program outside the app on the timeline, on tracks of the program's own (SCR-3).

```rust
let bench = OwnTracks::open(&Options::new("supply test"), Mode::Live)?;
bench.log("setpoint", volts(3.3), None)?;
bench.log("state", "ramping", None)?;
bench.close(Millis::new(2_000));
```

- A name is a track, made with its first value. That value fixes the unit; a later one converts to it or is refused.
- Any thread calls. One thread of the crate sends, in calls as large as the command API takes.
- `Mode::Live` never waits: while the app is away or slow, values are dropped and counted, and their track says how many.
- `Mode::Record` loses nothing in silence: a call waits up to a limit, then fails.
- After the app restarts the crate connects again and makes the tracks anew.
- `close` sends what waits, within the limit given.

Layer `domain`. The Python package (`sw_py`) puts its own names over it.
