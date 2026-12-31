# sw_clock

Device time mapped onto the host clock, so tracks of several devices align.

- `DeviceClock`: where a device's boot lies on the host clock, from one reading of the device's clock, and how it
  drifts from there. Its `error` says how far the time of an item may be off.
- `ClockFollower`: takes the readings while a recording runs and gives the clock that follows the drift.
- `Stamp`: how the time stamps of a stream count; a stamp that wraps is taken as the one closest to its arrival.

Layer `domain`.
