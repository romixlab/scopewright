# sw_delay

How far the drawn data of each source is behind its device, and in which part of the way, from samples of its items
(REC-26).

- `Delays`: the sources a store is written from. Whoever draws the store tells it once a frame what it drew.
- `Meter`: held by what writes a track; it takes the times of the newest item of a batch.
- `Reader`: tells the `Delay` over the last seconds, with its parts, and whether it grows.
- `track_name`: the name of the track that records a source's delay.

Every time is given by the caller, so the crate reads no clock.

Layer `domain`.
