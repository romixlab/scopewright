# sw_benchmarks

Benchmarks of the session's commands beside a window that draws, run by hand:

```sh
cargo run --release -p sw_benchmarks
```

Layer `tests`: nothing that ships reaches it.

## Appends to a made track

60 calls of `capture.append` with 1024 points each, in a session that has run for 643 s. The items start at 0 s or at
the time of the call, alone or beside a window that draws the timeline without a pause.

Before 25 Dec 2026 the gate wrote the arguments of every call out as text, twice for a long one, though only an approval,
an act and a few rules look at them. A time with nanoseconds in it costs more to write than a round one, so appends at
the live end were the slowest. The gate now reads the arguments at the first look alone.

Time of all 60 calls, `dev` profile, x86_64 build PC under other load, 25 Dec 2026:

| Items at | Window | Before | After |
|---|---|---:|---:|
| 0 s | none | 2.54 s | 0.34 s |
| now | none | 6.53 s | 0.30 s |
| 0 s | draws | 2.38 s | 0.80 s |
| now | draws | 6.56 s | 0.65 s |
