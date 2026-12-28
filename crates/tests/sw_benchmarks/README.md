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

## The demo's data

```sh
cargo build --release -p sw_worker -p sw_benchmarks
target/release/sw_benchmarks demo          # opens the demo
# the script by itself from the files of its text, without a rebuild
target/release/sw_benchmarks engine crates/domain/sw_script/src/tour/{data_begin,shape,data}.rhai
```

`session.demo` opened 5 times, with the tour of the demo as scripts. Its tracks come from the Rust scenes, or from the script
`demo data`, in the app's own process or in a worker as the app runs it. The time is from the call to its answer: every track is
written then, and the analyses over them have begun. A second table splits the time of the script by scene, a third gives the
processor time of the script by itself, its calls answered at once.

Release profile, x86_64 build PC with 14 cores under other load (about 18), 27 Dec 2026, the shortest of 5 openings in each of 3 runs:

| The demo's data from | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| the Rust scenes | 451 ms | 415 ms | 623 ms |
| the script, in this process | 428 ms | 415 ms | 564 ms |
| the script, in a worker as in the app | 523 ms | 807 ms | 526 ms |

The load moves each number by up to 2 times, so compare only within a run. With little load the Rust scenes took 223 ms to 261 ms,
and the first form of the script 2302 ms in a worker.

What made the difference:

| Where the time went | Before | After |
|---|---|---|
| Long lists on their way to a command | an object of JSON for each number | the bytes written at once |
| A value of a script in memory | hundreds of bytes | 32 bytes |
| The scenes | one after another | side by side |
| Levels of digital lines | unpacked under the lock of the tapes | unpacked before it |
| The analyses of the sound and the CAN frames | after the last scene | beside the scenes still made |

## The start page

```sh
target/release/sw_benchmarks start
```

A round of the shipped start page, 60 s in frames of 16.667 ms, 5 times at once and not at the speed it plays at: the loop written in
Rust against the script `start page` in the app's own process. Both write the same data. The script writes it through the app's
commands, but its calls that move the view and open the XY view are answered at once, because no window draws them.

No numbers are kept here yet.
