"""The types of the extension module. tests/test_stubs.py holds them to it."""

import os
from collections.abc import Iterator, Sequence
from datetime import timedelta
from fractions import Fraction
from pathlib import Path
from typing import Any, Literal, Protocol, TypeAlias, final

import numpy as np
import numpy.typing as npt

__version__: str

class _QuantityOfTime(Protocol):
    """A quantity of time of the package `wire_weaver`."""

    @property
    def dim(self) -> dict[str, Any] | None: ...
    @property
    def origin(self) -> str | None: ...
    def to_si(self) -> float: ...

Time: TypeAlias = float | str | timedelta | _QuantityOfTime
"""A time from the start of the run: seconds, a text such as `"2.5 ms"`, a timedelta or a quantity of time."""

def open(path: str | os.PathLike[str]) -> Project:
    """Open the project at `path` to read it as it is now.

    Only its index is read here; samples, events and cells are read when they are asked for. The project is never
    written, repaired or locked, also while the app records into it: open it again to see what came since.

    The samples of a project lie in the folder `<name>.files` beside it: copy both.

    Raises MissingFileError, FileReadError or DamagedError. Warns with DamageWarning when a part does not read,
    and with UnfinishedWarning when the file has no end: it is still written, or was not copied whole.
    """

@final
class Project:
    """A project open to read. `project["name"]` is a run, a loop goes over all of them."""

    @property
    def path(self) -> Path:
        """Where it was opened."""
    @property
    def runs(self) -> list[Run]:
        """Its runs, in the order of the file."""
    @property
    def data(self) -> Data:
        """The tables, grids, pictures and files of its Data page."""
    @property
    def notes(self) -> list[Note]:
        """What was found wrong when it was opened."""
    def __getitem__(self, name: str) -> Run:
        """The run named `name`. Raises UnknownNameError, or AmbiguousNameError when several have the name."""
    def __iter__(self) -> Iterator[Run]: ...
    def __len__(self) -> int: ...

@final
class Run:
    """A run: one time axis, with the tracks on it. `run["name"]` is a track, a loop goes over all of them."""

    @property
    def name(self) -> str:
        """Its name; that of the imported file for a run of a file."""
    @property
    def kind(self) -> Literal["recording", "bench", "file", "result"]:
        """What wrote it: a recording, acts on hardware while nothing recorded, an imported file, an analysis."""
    @property
    def tape(self) -> str | None:
        """The name of the tape it lies on; None when it lies on none."""
    @property
    def finished(self) -> bool:
        """False while it is written, or when its writer went away."""
    @property
    def started_ns(self) -> int | None:
        """When its time 0 was, in nanoseconds since 1 Jan 1970 UTC; None when the project does not know."""
    @property
    def tracks(self) -> list[Track]:
        """Its tracks, in the order of the file.

        Warns with DamageWarning when tracks lie in files that are not beside the project or do not read: it lists the
        others.
        """
    def __getitem__(self, name: str) -> Track:
        """The track named `name`.

        Raises UnknownNameError, or AmbiguousNameError when several have the name; for a name that may be in a file of
        the run that does not read, MissingFileError or DamagedError.
        """
    def __iter__(self) -> Iterator[Track]: ...

@final
class Track:
    """A track of a run: samples at a steady rate, or events."""

    @property
    def name(self) -> str:
        """Its name."""
    @property
    def kind(self) -> Literal["samples", "events", "grid"]:
        """What it holds."""
    @property
    def unit(self) -> str:
        """The unit of its values, `"V"`; empty when it has none."""
    @property
    def run(self) -> Run:
        """The run it belongs to."""
    @property
    def dimensions(self) -> dict[str, str]:
        """What tells it apart from others: `{"bus": "can0"}`."""
    @property
    def rate(self) -> Fraction:
        """Samples a second, exact. Raises RefusedError for a track without samples."""
    @property
    def channels(self) -> list[str]:
        """The names of the numbers of each sample. Raises RefusedError for a track without samples."""
    @property
    def dtype(self) -> np.dtype[Any]:
        """The type its samples are recorded in. Raises RefusedError for a track without samples."""
    def samples(
        self,
        start: Time | None = None,
        stop: Time | None = None,
        *,
        channels: Sequence[int | str] | None = None,
    ) -> Samples:
        """The samples from `start` to before `stop`, all of them without either.

        Nothing is decoded before the arrays are asked for, and then only the pieces the span needs.

        A stretch nothing was recorded over is told by a GapWarning and in `gaps`. A span that reaches past what an
        unfinished run holds raises UnfinishedError; without a `stop` the samples so far come with an
        UnfinishedWarning. Samples that do not read raise DamagedError.
        """
    def overview(self, points: int = 2000, start: Time | None = None, stop: Time | None = None) -> Overview:
        """The least and greatest value of each of `points` equal parts of the span, for a plot of it.

        Read from the stored summaries, so it is quick for a long track. A summary may reach a little past its part.
        """
    def events(self, start: Time | None = None, stop: Time | None = None) -> Events:
        """The events that start from `start` to before `stop`, in the order of their starts."""

@final
class Samples:
    """The samples of a span: arrays of one row, or of a row for each channel when there are several.

    The arrays hold the samples one after the other, also over a gap: `gaps` says where, and `times()` has the time of
    each sample.
    """

    @property
    def raw(self) -> npt.NDArray[Any]:
        """The samples as recorded, in the dtype of the track. Decoded once, then the same array each time."""
    def scaled(self) -> npt.NDArray[np.float32]:
        """The samples in `unit`. Decoded anew each time."""
    def times(self) -> npt.NDArray[np.float64]:
        """The time of each sample, in seconds from the start of the run."""
    @property
    def rate(self) -> Fraction:
        """Samples a second, exact."""
    @property
    def unit(self) -> str:
        """The unit of `scaled()`."""
    @property
    def start_ns(self) -> int | None:
        """The time of the first sample, in nanoseconds from the start of the run; None without samples."""
    @property
    def channels(self) -> list[str]:
        """The names of the rows."""
    @property
    def gaps(self) -> list[Gap]:
        """The stretches of the span nothing was recorded over."""
    @property
    def notes(self) -> list[Note]:
        """What the call warned of."""
    def __len__(self) -> int:
        """How many samples each channel has."""

@final
class Overview:
    """The least and greatest values of a span: arrays of one row, or of a row for each channel."""

    @property
    def min(self) -> npt.NDArray[np.float64]:
        """The least value of each part, in `unit`; NaN where nothing was recorded."""
    @property
    def max(self) -> npt.NDArray[np.float64]:
        """The greatest value of each part, in `unit`; NaN where nothing was recorded."""
    @property
    def times(self) -> npt.NDArray[np.float64]:
        """Where each part starts, in seconds from the start of the run."""
    @property
    def unit(self) -> str:
        """The unit of the values."""
    @property
    def channels(self) -> list[str]:
        """The names of the rows."""
    @property
    def gaps(self) -> list[Gap]:
        """The stretches of the span nothing was recorded over."""
    @property
    def notes(self) -> list[Note]:
        """What the call warned of."""
    def __len__(self) -> int:
        """How many parts there are."""

@final
class Events:
    """Events as columns: `start` and `duration`, then one for each field of the events.

    Polars, pyarrow and pandas take it as it is: `polars.DataFrame(events)`, `pyarrow.table(events)`. `events["id"]` is
    a numpy array. `duration` is missing while an event has no end.
    """

    @property
    def names(self) -> list[str]:
        """The names of the columns."""
    @property
    def units(self) -> dict[str, str]:
        """The units of the columns that have one."""
    @property
    def gaps(self) -> list[Gap]:
        """The stretches of the span nothing was recorded over."""
    @property
    def notes(self) -> list[Note]:
        """What the call warned of."""
    def numpy(self) -> dict[str, npt.NDArray[Any]]:
        """Every column as a numpy array; see `Columns.numpy`."""
    def __getitem__(self, name: str) -> npt.NDArray[Any]:
        """The column `name` as a numpy array; see `Columns.numpy`."""
    def __len__(self) -> int:
        """How many events there are."""
    def __arrow_c_stream__(self, requested_schema: object | None = None) -> object: ...
    def __arrow_c_schema__(self) -> object: ...

@final
class Columns:
    """Columns of a table, which Polars, pyarrow and pandas take as they are."""

    @property
    def names(self) -> list[str]:
        """The names of the columns."""
    @property
    def units(self) -> dict[str, str]:
        """The units of the columns that have one."""
    def numpy(self) -> dict[str, npt.NDArray[Any]]:
        """Every column as a numpy array.

        A missing number is NaN and a missing time NaT. Whole numbers and booleans with a missing one are a masked
        array. Texts and bytes are arrays of objects, None where one is missing.
        """
    def __getitem__(self, name: str) -> npt.NDArray[Any]:
        """The column `name` as a numpy array. Raises UnknownNameError."""
    def __len__(self) -> int:
        """How many rows there are."""
    def __arrow_c_stream__(self, requested_schema: object | None = None) -> object: ...
    def __arrow_c_schema__(self) -> object: ...

@final
class Gap:
    """A stretch nothing was recorded over."""

    @property
    def index(self) -> int:
        """The number of the first sample or event after it, among those read."""
    @property
    def start_ns(self) -> int:
        """Where it starts, in nanoseconds from the start of the run."""
    @property
    def duration_ns(self) -> int:
        """How long it is, in nanoseconds."""

@final
class Note:
    """Something to know of what was read. `str(note)` is its text."""

    @property
    def kind(self) -> Literal["gap", "unfinished", "damage"]:
        """What it is about."""
    @property
    def text(self) -> str:
        """What it says."""

@final
class Data:
    """What the Data page of a project keeps. `data["data/sweeps/gain"]` is one thing, a loop goes over the list."""

    def list(self) -> list[Entry]:
        """Everything it keeps, by path."""
    def __getitem__(self, path: str) -> Table | Grid | File:
        """What is kept at `path`. Raises UnknownNameError, or DamagedError when it does not read."""
    def __iter__(self) -> Iterator[Entry]: ...

@final
class Entry:
    """One thing a project keeps."""

    @property
    def path(self) -> str:
        """Its path: `data/sweeps/gain`, `files/setup.jpg`."""
    @property
    def kind(self) -> Literal["table", "grid", "picture", "file", "unreadable"]:
        """What it is."""
    @property
    def problem(self) -> str | None:
        """Why it does not read; None when it does."""

@final
class Table:
    """A table of a project."""

    @property
    def names(self) -> list[str]:
        """The names of its columns, from the left."""
    @property
    def units(self) -> dict[str, str]:
        """The units of the columns that have one."""
    @property
    def conditions(self) -> dict[str, str | tuple[float, str]]:
        """What held for the whole table: a text, or a number with its unit."""
    @property
    def notes(self) -> list[Note]:
        """What opening it warned of."""
    def read(self, columns: Sequence[str] | None = None) -> Columns:
        """Its rows, of the named `columns` or of all."""
    def __len__(self) -> int:
        """How many rows it has."""

@final
class Grid:
    """A grid of a project: a value for each place on its axes."""

    @property
    def axes(self) -> list[GridAxis]:
        """Its axes, in the order of the dimensions of `read()`."""
    @property
    def quantities(self) -> dict[str, str]:
        """What it holds at each place, with the units."""
    @property
    def conditions(self) -> dict[str, str | tuple[float, str]]:
        """What held for the whole grid: a text, or a number with its unit."""
    def read(self, quantity: str | None = None) -> npt.NDArray[np.float64] | npt.NDArray[np.complex128]:
        """The cells of `quantity`, of its first one without a name; NaN where one is missing."""

@final
class GridAxis:
    """An axis of a grid."""

    @property
    def name(self) -> str:
        """Its name."""
    @property
    def unit(self) -> str:
        """The unit of its places."""
    @property
    def places(self) -> npt.NDArray[np.float64]:
        """Where its cells lie."""
    def __len__(self) -> int:
        """How many places it has."""

@final
class File:
    """A file or a picture kept in a project."""

    @property
    def media_type(self) -> str | None:
        """What it is: `"image/png"`; None when the project does not say."""
    def read(self) -> bytes:
        """Its bytes. Raises TooMuchError for a file too large for one read."""
    def __len__(self) -> int:
        """How many bytes it has."""

class _QuantityOfAny(Protocol):
    """A quantity of this package or of `wire_weaver`."""

    def __ww_quantity__(self) -> tuple[Any, ...]: ...

@final
class Quantity:
    """A number with its unit: `Quantity("3300 mV")`, or `3.3 * sw.V`.

    It calculates with its unit: V times A is W, V divided by A is Ω, V + mV is V, and V + A raises RefusedError. It takes
    the quantities of the package `wire_weaver` beside its own.
    """

    __array_ufunc__: None

    def __new__(cls, text: str) -> Quantity:
        """The quantity `text` writes: a number and the symbol of a unit, with a prefix or without. Raises RefusedError."""
    @property
    def number(self) -> float:
        """The number in the unit without a prefix: 3.3 for 3300 mV."""
    @property
    def symbol(self) -> str:
        """The symbol of the unit, without a prefix: V."""
    def to_si(self) -> float:
        """The number in units of the SI: 3.3 for 3300 mV, 60 for 1 min."""
    def __ww_quantity__(self) -> tuple[Any, ...]: ...
    def __float__(self) -> float: ...
    def __add__(self, other: _QuantityOfAny) -> Quantity: ...
    def __radd__(self, other: Literal[0]) -> Quantity: ...
    def __sub__(self, other: _QuantityOfAny) -> Quantity: ...
    def __rsub__(self, other: _QuantityOfAny) -> Quantity: ...
    def __mul__(self, other: float | _QuantityOfAny) -> Quantity: ...
    def __rmul__(self, other: float) -> Quantity: ...
    def __truediv__(self, other: float | _QuantityOfAny) -> Quantity: ...
    def __rtruediv__(self, other: float) -> Quantity: ...
    def __neg__(self) -> Quantity: ...
    def __abs__(self) -> Quantity: ...
    def __lt__(self, other: _QuantityOfAny) -> bool: ...
    def __le__(self, other: _QuantityOfAny) -> bool: ...
    def __gt__(self, other: _QuantityOfAny) -> bool: ...
    def __ge__(self, other: _QuantityOfAny) -> bool: ...

@final
class _Tracks:
    """The tracks of a program in the running app: what `Bench` calls."""

    def __new__(cls, name: str, version: str, project: str | None, wait_ms: int | None) -> _Tracks: ...
    def log(self, values: list[tuple[str, float | str | _QuantityOfAny]], at_ns: int | None) -> None: ...
    def log_at(
        self, name: str, values: npt.NDArray[np.float64], unit: str | None, times_ns: npt.NDArray[np.int64]
    ) -> None: ...
    def log_samples(
        self, name: str, values: npt.NDArray[np.float64], unit: str | None, pace: tuple[float, int], at_ns: int | None
    ) -> None: ...
    def line(self, name: str | None, text: str, at_ns: int | None) -> None: ...
    @property
    def dropped(self) -> int: ...
    @property
    def trouble(self) -> str | None: ...
    @property
    def connected(self) -> bool: ...
    def flush(self, limit_ms: int) -> bool: ...
    def close(self, limit_ms: int) -> bool: ...
