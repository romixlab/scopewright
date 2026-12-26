# scopewright

Reads the projects of [Scopewright](https://github.com/romixlab/scopewright) (`.wwt` files) in Python, without the
app: samples as numpy arrays, events and tables as Arrow columns, and the files a project keeps.

It only reads. A project is never written, repaired or locked, also while the app records into it.

The samples of a project lie in the folder `<name>.files` beside it. To copy a project, copy both.

## Samples to numpy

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

## Events to Polars

```python
import polars as pl
import scopewright as sw

frames = pl.DataFrame(sw.open("bench.wwt")["first.csv"]["CAN"].events())
print(frames.group_by("id").agg(pl.len(), pl.col("length").sum()))
```

pyarrow and pandas take events the same way, and so do the rows of a table: `project.data["data/sweeps/gain"].read()`.
The package needs none of the three. `events["id"]` is a numpy array.

## Overview to a plot

```python
import matplotlib.pyplot as plt
import scopewright as sw

overview = sw.open("bench.wwt")["first.csv"]["ADC"].overview(1000)
plt.fill_between(overview.times, overview.min, overview.max, step="post")
plt.ylabel(overview.unit)
plt.savefig("overview.png")
```

Where a point covers many samples it is read from the summaries the project stores, so a long track needs no decoding.

## What is told and never guessed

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
rest. The reading is that of [sw_project_reader](../../domain/sw_project_reader). This crate only turns arguments and
results into Python's. A build of the workspace needs no Python: pyo3 builds for the stable ABI of Python 3.10, and
`.cargo/config.toml` tells it that the module is linked by the interpreter that loads it.
