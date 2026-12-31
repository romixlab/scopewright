# /// script
# requires-python = ">=3.10"
# dependencies = ["rerun-sdk==0.47.*", "numpy>=1.23", "pyarrow>=17", "scopewright"]
#
# [tool.uv.sources]
# scopewright = { path = "../crates/faces/sw_py" }
# ///
"""Sends chosen tracks of a Scopewright project to the Rerun viewer.

    uv run examples/to_rerun.py bench.wwt                                    # lists the tracks
    uv run examples/to_rerun.py bench.wwt --numbers ADC --logs console       # opens a viewer
    uv run examples/to_rerun.py bench.wwt --orientation attitude --save bench.rrd

- `--numbers`: samples in their unit, a line for each channel; of events a line for each column of numbers.
- `--states`: a lane that changes where the value does; of events the first column with text, else of numbers. An event
  with a duration ends its state unless the next one began.
- `--logs`: a line of text for each event, with every column that has a value.
- `--orientation`: four channels or columns named w, x, y and z, or ending so (`q_w`, `att.x`), as the rotation of axes.

All go on one timeline of dates, "utc", so tracks of several runs lie as in Scopewright, and `examples/rerun_bridge.py`
joins the playheads on it. A run whose date the project does not know is refused;
`--start` gives its time 0 one.

The first run builds the package `scopewright`, which needs Rust. The Rerun viewer sends usage data unless
`rerun analytics disable` was run once.
"""

from __future__ import annotations

import argparse
import sys
import warnings
from collections.abc import Callable
from datetime import datetime, timezone

import numpy as np
import pyarrow as pa
import rerun as rr
import scopewright as sw

TIMELINE = "utc"
ROWS_MAX = 1_000_000  # of one message to the viewer
TIME_COLUMNS = ("start", "duration")
AXES = "wxyz"


class Refused(Exception):
    """A track that cannot be sent as asked; the text says why."""


class Sender:
    """Sends tracks into one recording of Rerun."""

    def __init__(self, recording: rr.RecordingStream, start_ns: int | None) -> None:
        self._recording = recording
        self._start_ns = start_ns

    def numbers(self, path: str, track: sw.Track) -> int:
        """Sends each number as a point of a line. Answers with the count of rows, as the others do."""
        times, names, values = read_numbers(track)
        self._recording.log(path, rr.SeriesLines(names=[label(name, track.unit) for name in names]), static=True)
        self._send(path, self._dates(track, times), lambda part: rr.Scalars.columns(scalars=values[part]))
        return len(times)

    def states(self, path: str, track: sw.Track) -> int:
        """Sends the places where the value changes."""
        if track.kind == "events":
            times, states = states_of_events(track)
            lanes = [("", times, states)]
        else:
            times, names, values = read_numbers(track)
            lanes = [(name if len(names) > 1 else "", *changes(times, values[:, i])) for i, name in enumerate(names)]
        for name, at, states in lanes:
            lane = f"{path}/{rr.escape_entity_path_part(name)}" if name else path
            self._send(
                lane, self._dates(track, at), lambda part, states=states: rr.StateChange.columns(state=states[part])
            )
        return sum(len(at) for _, at, _ in lanes)

    def logs(self, path: str, track: sw.Track) -> int:
        """Sends each event as a line of text."""
        events = events_of(track)
        columns = [(name, events.units.get(name, ""), events[name]) for name in names_of(events)]
        if not columns:
            raise Refused("its events hold nothing but times")
        if len(columns) == 1:
            lines = [text(value) for value in columns[0][2]]
        else:
            rows = zip(*(column for _, _, column in columns))
            lines = [
                "  ".join(f"{name}={text(v)}{unit}" for (name, unit, _), v in zip(columns, row) if text(v))
                for row in rows
            ]
        self._send(path, self._dates(track, ns(events["start"])), lambda part: rr.TextLog.columns(text=lines[part]))
        return len(events)

    def orientation(self, path: str, track: sw.Track) -> int:
        """Sends each quaternion as the rotation of a set of axes."""
        times, names, values = read_numbers(track)
        ends = [name.lower()[-1:] for name in names]
        if any(ends.count(axis) != 1 for axis in AXES):
            raise Refused(f"an orientation needs one number each that ends in w, x, y and z; it has {', '.join(names)}")
        turned = values[:, [ends.index(axis) for axis in "xyzw"]]
        self._recording.log(path, rr.TransformAxes3D(1.0), static=True)
        self._send(path, self._dates(track, times), lambda part: rr.Transform3D.columns(quaternion=turned[part]))
        return len(times)

    def _dates(self, track: sw.Track, times: np.ndarray) -> np.ndarray:
        """Times of the run in ns as dates."""
        zero = track.run.started_ns
        if zero is None:
            zero = self._start_ns
        if zero is None:
            raise Refused(
                f'the project knows no date for the run "{track.run.name}": give that of its time 0 with --start'
            )
        return (times + zero).astype("datetime64[ns]")

    def _send(self, path: str, dates: np.ndarray, columns: Callable[[slice], rr.ComponentColumnList]) -> None:
        for first in range(0, len(dates), ROWS_MAX):
            part = slice(first, first + ROWS_MAX)
            self._recording.send_columns(path, [rr.TimeColumn(TIMELINE, timestamp=dates[part])], columns(part))


def paths_of(project: sw.Project) -> list[str]:
    """Where each run goes in the viewer: its name, with a number from the second run of that name on."""
    paths: list[str] = []
    for run in project:
        name, number = run.name or "run", 2
        path = rr.escape_entity_path_part(name)
        while path in paths:
            path, number = rr.escape_entity_path_part(f"{name} {number}"), number + 1
        paths.append(path)
    return paths


def label(name: str, unit: str) -> str:
    return f"{name} [{unit}]" if unit else name


def ns(times: np.ndarray) -> np.ndarray:
    return times.astype("timedelta64[ns]").astype(np.int64)


def text(value: object) -> str:
    """A value as text; bytes as hex."""
    if isinstance(value, bytes):
        return value.hex(" ")
    return "" if value is None or value is np.ma.masked else str(value)


def events_of(track: sw.Track) -> sw.Events:
    if track.kind != "events":
        raise Refused(f"it holds {track.kind}, not events")
    return track.events()


def names_of(events: sw.Events) -> list[str]:
    """The columns that are not its times."""
    return [name for name in events.names if name not in TIME_COLUMNS]


def is_number(column: np.ndarray) -> bool:
    return column.dtype.kind in "biuf"


def read_numbers(track: sw.Track) -> tuple[np.ndarray, list[str], np.ndarray]:
    """The times in ns of the run, the name of each number, and a row of numbers for each time."""
    if track.kind == "events":
        events = track.events()
        columns = {name: events[name] for name in names_of(events)}
        names = [name for name, column in columns.items() if is_number(column)]
        if not names:
            raise Refused("its events hold no numbers")
        values = [np.ma.filled(np.ma.asarray(columns[name]).astype(np.float64), np.nan) for name in names]
        return ns(events["start"]), names, np.stack(values, axis=1)
    if track.kind != "samples":
        raise Refused(f"it holds a {track.kind}, not numbers over time")
    samples = track.samples()
    # exact to the nanosecond for a run of 100 days
    times = np.rint(samples.times() * 1e9).astype(np.int64)
    return times, samples.channels, np.atleast_2d(samples.scaled()).T


def changes(times: np.ndarray, values: np.ndarray) -> tuple[np.ndarray, pa.Array]:
    """The first value and each that differs from the one before."""
    first = np.ones(len(values), dtype=bool)
    first[1:] = values[1:] != values[:-1]
    return times[first], pa.array([f"{value:g}" for value in values[first]], pa.string())


def states_of_events(track: sw.Track) -> tuple[np.ndarray, pa.Array]:
    """The start of each event with its state, and the end of each that no other follows at once, with none."""
    events = track.events()
    names = names_of(events)
    if not names:
        raise Refused("its events hold nothing but times")
    texts = {name: [text(value) or None for value in events[name]] for name in names}
    # an optional column may hold no text at all
    name = next((name for name in names if not is_number(events[name]) and any(texts[name])), None)
    if name is None:
        name = next((name for name in names if is_number(events[name])), names[0])
    starts, states = ns(events["start"]), texts[name]
    lasting = events["duration"]
    # an event without an end, or without a length, holds until the next one
    has_end = ~np.isnat(lasting) & (lasting > np.timedelta64(0, "ns"))
    ends = starts + np.where(has_end, ns(lasting), 0)
    has_end[:-1] &= ends[:-1] < starts[1:]
    times = np.concatenate([starts, ends[has_end]])
    order = np.argsort(times, kind="stable")
    return times[order], pa.array(states + [None] * int(has_end.sum()), pa.string()).take(pa.array(order))


def found(project: sw.Project, name: str, run: str | None) -> list[tuple[str, sw.Track]]:
    """The tracks with the name, in every run or in those of the name `run`, each with its path in the viewer."""
    tracks = [
        (f"{path}/{rr.escape_entity_path_part(name)}", track)
        for path, each in zip(paths_of(project), project)
        if run is None or each.name == run
        for track in each
        if track.name == name
    ]
    if not tracks:
        raise Refused("no such track; without a choice of tracks the program lists them")
    return tracks


def list_tracks(project: sw.Project) -> None:
    for run in project:
        date = run.started_ns
        when = "no date" if date is None else f"{np.datetime64(date, 'ns')} UTC"
        print(f"{run.name}  ({run.kind}, {when})")
        for track in run:
            holds = ", ".join(track.channels if track.kind == "samples" else [])
            print(f"  {track.name}  ({track.kind}{': ' + holds if holds else ''})")


def date_of(value: str) -> int:
    """The ns since 1970 of a date such as `2026-12-31T09:30`, in UTC unless it names its zone."""
    date = datetime.fromisoformat(value)
    if date.tzinfo is None:
        date = date.replace(tzinfo=timezone.utc)
    return round(date.timestamp() * 1_000_000) * 1000


def arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Sends chosen tracks of a Scopewright project to the Rerun viewer.")
    parser.add_argument("project", help="the project, a .wwt file; alone it lists the tracks")
    for kind, what in KINDS.items():
        parser.add_argument(f"--{kind}", nargs="+", default=[], metavar="TRACK", help=f"tracks to send as {what}")
    parser.add_argument("--run", help="only tracks of the run with this name")
    parser.add_argument("--start", type=date_of, metavar="DATE", help="the date of time 0 for runs without one, in UTC")
    to = parser.add_mutually_exclusive_group()
    to.add_argument("--viewer", metavar="URL", help="a viewer that runs, such as rerun+http://127.0.0.1:9876/relay")
    to.add_argument("--save", metavar="FILE", help="a .rrd file to write; without both a viewer opens")
    return parser.parse_args()


KINDS = {"numbers": "lines", "states": "lanes of states", "logs": "text", "orientation": "a rotation"}


def main() -> int:
    args = arguments()
    warnings.formatwarning = lambda message, *_: f"{message}\n"
    try:
        project = sw.open(args.project)
        chosen = [(kind, name) for kind in KINDS for name in getattr(args, kind)]
        if not chosen:
            list_tracks(project)
            return 0
        tracks = []
        for kind, name in chosen:
            try:
                tracks += [(kind, *each) for each in found(project, name, args.run)]
            except Refused as why:
                raise Refused(f"{name}: {why}") from why
        recording = rr.RecordingStream("scopewright")
        if args.save:
            recording.save(args.save)
        elif args.viewer:
            recording.connect_grpc(args.viewer)
        else:
            recording.spawn()
        sender = Sender(recording, args.start)
        for kind, path, track in tracks:
            try:
                count = getattr(sender, kind)(path, track)
            except Refused as why:
                raise Refused(f"{track.name}: {why}") from why
            print(f"{path}: {count} rows as {KINDS[kind]}")
        recording.disconnect()
    except (Refused, sw.ScopewrightError, OSError) as why:
        print(why, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
