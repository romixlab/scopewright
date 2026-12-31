# Scopewright from Python

The package `scopewright` does two things. It reads a project without the app, and it puts values of a running program on
the timeline of the open app. It does not send commands to the app or its devices: use a script or MCP for that.

## Get the package

The package is in the source of Scopewright, in `crates/faces/sw_py`. Its build needs Rust. Ask the person before you
install something. Take the source of the same version as the app: for live values the two must fit.

```sh
pip install ./scopewright/crates/faces/sw_py
```

## Read a project

`sw.open` changes nothing and locks nothing. `project["run"]["track"]` is a track, by the names on the timeline. Times count from the
start of the run, in seconds or as a text such as `"2.5 ms"`.

<!-- text:from example read_project.py -->

```python
"""Prints the runs of a project, with the range and mean of its samples and the number of its events.

It only reads, so the project may be open in Scopewright, or be recorded into, meanwhile.
"""

import argparse

import numpy as np
import scopewright as sw


def main():
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("project", help="the project's file, NAME.wwt, with its folder NAME.files beside it")
    project = sw.open(arguments.parse_args().project)

    for run in project:
        print(run.name if run.finished else f"{run.name}, not finished")
        for track in run:
            if track.kind == "samples":
                samples = track.samples()
                # one row for each channel, also when there is only one
                for channel, values in zip(samples.channels, np.atleast_2d(samples.scaled())):
                    if values.size:
                        spread = f"{values.min():g} to {values.max():g}, mean {values.mean():g} {samples.unit}"
                        print(f"  {track.name} {channel}: {values.size} samples, {spread}")
                for gap in samples.gaps:
                    print(f"  {track.name}: not recorded for {gap.duration_ns / 1e9:g} s from {gap.start_ns / 1e9:g} s")
            elif track.kind == "events":
                events = track.events()
                print(f"  {track.name}: {len(events)} events with {', '.join(events.names)}")


if __name__ == "__main__":
    main()
```

<!-- text:end -->

- `track.samples(start, stop)` reads a span. A long track read whole takes much memory.
- `track.overview(1000)` gives the least and greatest value of 1,000 parts: use it for a plot of a long track.
- `samples.scaled()` is in `samples.unit`, `samples.raw` is as recorded.
- `track.events()` goes into `polars.DataFrame(..)` or `pyarrow.table(..)` as it is. `events["id"]` is a numpy array.
- `project.data["data/sweeps/gain"].read()` is a table of the project.

## Put values on the timeline

`sw.live` never holds the program up: while the app is away, it drops values and counts them. `sw.record` waits for the app,
and fails when a value is lost: take it for a test.

<!-- text:from example supply_log.py -->

```python
"""Steps a supply and puts its voltage on the timeline of the open Scopewright, with a verdict for each step.

The supply is a made one: in a real test, `set_volts` and `read_volts` talk to the instrument.
"""

import time

import scopewright as sw

SETTLED = 0.05  # volts from the setpoint


class Supply:
    """A supply that settles within some tens of milliseconds."""

    def __init__(self):
        self.setpoint = self.rail = 0.0

    def set_volts(self, volts):
        self.setpoint = volts

    def read_volts(self):
        self.rail += (self.setpoint - self.rail) * 0.2
        return self.rail


def main():
    supply = Supply()
    # waits up to 10 s for the app, then fails with a WaitedError
    with sw.record("supply log", wait=10) as bench:
        for volts in (1.8, 3.3, 5.0):
            supply.set_volts(volts)
            bench.log("setpoint", volts * sw.V)
            for _ in range(40):
                measured = supply.read_volts()
                bench.log("rail", measured * sw.V)
                time.sleep(0.002)
            passed = abs(measured - volts) < SETTLED
            bench.log("verdict", "passed" if passed else "failed")
            print(f"{'PASS' if passed else 'FAIL'} {volts} V: {measured:.3f} V")


if __name__ == "__main__":
    main()
```

<!-- text:end -->

- A number with its unit is `3.3 * sw.V`. The first value of a name fixes its unit.
- Values with a time of their own take `at=`, arrays take `rate=` or `times=`.

## What misleads

- A stretch that was not recorded gives a `GapWarning`, and `gaps` says where it is. Tell it with each mean or count over it.
- `run.finished` is false while a run is written, or when its writer went away. The last samples may be missing.
- Two runs may have one name. `AmbiguousNameError` says how to reach each.
- The samples lie in the folder `NAME.files` beside the project. Without it, `MissingFileError` names it.
