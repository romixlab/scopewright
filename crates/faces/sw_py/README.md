# scopewright

```python
import scopewright as sw

bench = sw.live("supply test")
bench.log("setpoint", 3.3 * sw.V)
bench.log("state", "ramping")
```

The values of a program lie on the timeline of the running
[Scopewright](https://github.com/romixlab/scopewright), beside what the app records. The package also reads projects
(`.wwt` files) without the app: samples as numpy arrays, events and tables as Arrow columns, and the files a project keeps.

- [Values on the timeline](#values-on-the-timeline)
- [Projects without the app](#projects-without-the-app)

## Values on the timeline

Start Scopewright first. The program appears in it under the name given to `live`, and each name it logs is a track.

| Call | On the timeline |
| --- | --- |
| `bench.log("rail", 3.3)` | a number, which holds until the next one |
| `bench.log("rail", 3300 * sw.mV)`, `bench.log("rail", 3.3, unit="V")` | a number with a unit; the first one fixes the unit of the track |
| `bench.log("state", "ramping")` | a state, which holds until the next one |
| `bench.log("pid", {"p": 0.1, "i": 0.02})` | a group at one time: `pid.p` and `pid.i`; a dataclass works too |
| `bench.log("wave", array, unit="mV", rate=48 * sw.kHz)` | samples at a rate, of any length; two dimensions have a row for each channel |
| `bench.log("rail", array, times=moments)` | single values, each at a moment of its own |
| `bench.line("the load is on")` | a line on the track `log` |

The time is now, or `at=`: seconds since 1970 as `time.time()` gives them, a datetime with a time zone, or a datetime64.
`sw.V`, `sw.mA` and the like are one of a unit; any other is `sw.Quantity("1 N·m")`, and quantities of `wire_weaver` work as they
are. A program names its tracks at its start: the app keeps 32 runs open, and names that are new at the same time share one.

Python's logging goes to the track `log` with one line:

```python
import logging

import scopewright as sw

bench = sw.live("supply test")
logging.getLogger().addHandler(bench.handler())
logging.getLogger("load").warning("the current limit is reached")
```

### When the app is away or slow

| | `sw.live` | `sw.record` |
| --- | --- | --- |
| For | a loop that must not stand still | a test that must miss nothing |
| A call while the app is away or slow | drops the values and returns at once | waits, `wait=10` seconds at most, then `WaitedError` |
| How it is told | `bench.dropped`, one `DroppedWarning`, a text on the track where values are missing | `LostError` once a value is lost all the same |

Both connect again by themselves and say on the track `log` how long the app was away. The app that comes back has a new
session, so the tracks begin anew there. A connection lost in the middle of a call leaves open whether its values arrived.

```python
import scopewright as sw

with sw.record("load step", wait=5) as bench:
    for amps in (0.5, 1.0, 2.0):
        bench.log("load", amps * sw.A)
```

The end of the program, or of the block, sends what still waits: for 2 seconds at most with `live`, for `wait` seconds with
`record`. `bench.close(limit)` does the same at any time. Any thread and any coroutine may call a bench; a call of `record` may wait, so
a coroutine makes it with `asyncio.to_thread`.

Whole programs: [a supply test](examples/supply_test.py) and [a PID loop](examples/pid_loop.py).

## Projects without the app

Reading changes nothing. A project is never written, repaired or locked, also while the app records into it.

The samples of a project lie in the folder `<name>.files` beside it. To copy a project, copy both.

### Samples to numpy

```python
import scopewright as sw

project = sw.open("bench.wwt")
samples = project["first.csv"]["ADC"].samples(2.0, "5.5 s")

volts = samples.scaled()  # float32, in samples.unit
stored = samples.raw  # as recorded: integers stay integers
print(len(samples), samples.rate, samples.unit, volts.max(), stored.dtype)
```

Times count from the start of the run: seconds, a text such as `"2.5 ms"`, a `timedelta` or a quantity of
`wire_weaver`. A track of several channels gives a row for each.

### Events to Polars

```python
import polars as pl
import scopewright as sw

frames = pl.DataFrame(sw.open("bench.wwt")["first.csv"]["CAN"].events())
print(frames.group_by("id").agg(pl.len(), pl.col("length").sum()))
```

pyarrow and pandas take events the same way, and so do the rows of a table: `project.data["data/sweeps/gain"].read()`.
The package needs none of the three. `events["id"]` is a numpy array.

### Overview to a plot

```python
import matplotlib.pyplot as plt
import scopewright as sw

overview = sw.open("bench.wwt")["first.csv"]["ADC"].overview(1000)
plt.fill_between(overview.times, overview.min, overview.max, step="post")
plt.ylabel(overview.unit)
plt.savefig("overview.png")
```

Where a point covers many samples it is read from the summaries the project stores, so a long track needs no decoding.

### What is told and never guessed

| What | How |
| --- | --- |
| Nothing was recorded over a part of the span | `GapWarning`, and `gaps` with the place and length of each |
| The run is still written, or its writer went away | `UnfinishedWarning`; `UnfinishedError` for a `stop` past what the file holds |
| A part does not read | `DamagedError`; `DamageWarning` where the rest could be given |
| The folder of samples is missing | `MissingFileError` |
| Several runs or tracks have the name | `AmbiguousNameError`, which says how to reach each |

Every exception is a `ScopewrightError`, every warning a `ScopewrightWarning`. To stop at a warning:
`warnings.simplefilter("error", sw.ScopewrightWarning)`.

## Work on it

`just test-py` builds the module with maturin and runs the tests; [uv](https://docs.astral.sh/uv/) brings Python and the
rest. The reading is that of [sw_project_reader](../../domain/sw_project_reader), the sending that of
[sw_own_tracks](../../domain/sw_own_tracks). The tests connect to the real command API, served without a window by
[sw_app_testkit](../../tests/sw_app_testkit). This crate only turns arguments and
results into Python's. A build of the workspace needs no Python: pyo3 builds for the stable ABI of Python 3.10, and
`.cargo/config.toml` tells it that the module is linked by the interpreter that loads it.
