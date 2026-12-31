"""Values of this program on the timeline of the running app: `live`, `record` and the `Bench` they give."""

import atexit
import dataclasses
import enum
import logging
import threading
import time
import warnings
import weakref
from collections.abc import Iterator, Mapping
from datetime import datetime, timedelta, timezone
from types import TracebackType
from typing import Any, Final, TypeAlias

import numpy as np

from ._errors import DroppedWarning, LostError, RefusedError
from ._scopewright import Quantity, _Tracks

CLOSE_WAIT_MAX: Final = 2.0
"""The seconds the end of a program waits for the app at most, where `close` is given no other limit."""

RECORD_WAIT: Final = 10.0
"""The seconds a call of `record` waits for the app, where it is given no other limit."""

FIELDS_DEEP_MAX: Final = 8
"""How deep the fields of a struct may lie in each other."""

Moment: TypeAlias = float | datetime | np.datetime64
"""A moment of the calendar: seconds since 1970 as `time.time()` gives them, a datetime with a time zone or a datetime64 in UTC."""

_EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)
_WAIT_MS_MAX = 2**32 - 1
_HERTZ = Quantity("1 Hz")

_open: "weakref.WeakSet[Bench]" = weakref.WeakSet()


def live(name: str, *, project: str | None = None, version: str = "") -> "Bench":
    """Connect to the running app as `name`, to put values on its timeline while the program runs.

    A call never waits for the app. While the app is away or slow the values are dropped: `dropped` counts them, a
    DroppedWarning comes once, and the track says what it misses. The program connects again by itself.

    `project` names the open project the tracks go to, where it is not the one in front.

    Raises NotConnectedError when no app is running.
    """
    return Bench(_Tracks(name, version, project, None), None)


def record(name: str, *, wait: float = RECORD_WAIT, project: str | None = None, version: str = "") -> "Bench":
    """Connect as `live` does, for a test that must miss nothing: a call waits for the app, at most `wait` seconds.

    Then it raises WaitedError. Once a value is lost all the same, every later call raises LostError, and so does the
    end of a `with` block. In a coroutine use `asyncio.to_thread(bench.log, ...)`, as a call may wait.
    """
    return Bench(_Tracks(name, version, project, _millis(wait)), wait)


class Bench:
    """The tracks of this program on the timeline, by name. `live` and `record` make one.

    Any thread may call it, and so may a coroutine. A forked process makes one of its own. The end of the program sends
    what still waits, for CLOSE_WAIT_MAX seconds at most, or as long as a call of `record` waits.
    """

    def __init__(self, tracks: _Tracks, wait: float | None) -> None:
        self._tracks = tracks
        self._wait = wait
        self._closed = False
        self._warned = False
        self._lock = threading.Lock()
        _open.add(self)

    def log(
        self,
        name: str,
        value: Any,
        *,
        unit: str | Quantity | None = None,
        rate: float | str | Quantity | None = None,
        times: Any = None,
        at: Moment | None = None,
    ) -> None:
        """Put `value` on the track `name`, now or at the moment `at`. The first value makes the track.

        - A number, plain, with a `unit` or as a quantity (`3.3 * sw.V`), holds until the next one. The first one fixes
          the unit: later ones convert to it, or raise RefusedError.
        - A text is a state, which holds until the next one. An enum goes by its name.
        - A dict or a dataclass is a group: each field on a track `name.field`, all at one time. A field of None is left out.
        - An array with a `rate`, in Hz or as a quantity, is samples; one of two dimensions has a row for each channel.
          Without `at` the first array ends now, and the next go on where the last one ended. An array of any length is
          cut into calls by itself. NaN leaves a gap.
        - An array with `times`, one moment for each value in rising order, is single values.

        Raises RefusedError for what does not fit, and then takes nothing. With `record` also WaitedError or LostError.
        """
        at_ns = None if at is None else _nanos(at)
        if _is_array(value):
            self._log_array(name, value, _symbol(unit), rate, times, at_ns)
        elif rate is not None or times is not None:
            raise RefusedError("a rate or times go with an array of numbers")
        else:
            values = [(path, _single(path, one, unit)) for path, one in _fields(name, value, 0)]
            if values:
                self._tracks.log(values, at_ns)
        self._warn()

    def line(self, text: str, *, name: str | None = None, at: Moment | None = None) -> None:
        """Put the line `text` on the track `log`, or on the track `name`: it marks a moment and does not hold."""
        self._tracks.line(name, text, None if at is None else _nanos(at))
        self._warn()

    def handler(self, level: int | str = logging.NOTSET) -> logging.Handler:
        """Give a handler for Python's logging, which puts each record on the track `log`.

        >>> logging.getLogger().addHandler(bench.handler())
        """
        return _Handler(self, level)

    @property
    def dropped(self) -> int:
        """How many values did not reach the timeline."""
        return self._tracks.dropped

    @property
    def trouble(self) -> str | None:
        """Why values were lost, the last time any were; None when none were."""
        return self._tracks.trouble

    @property
    def connected(self) -> bool:
        """Whether the app takes values now."""
        return self._tracks.connected

    @property
    def closed(self) -> bool:
        """Whether `close` was called: later values are refused."""
        return self._closed

    def flush(self, limit: float = CLOSE_WAIT_MAX) -> bool:
        """Wait until no value waits any more, at most `limit` seconds. False when some were lost or still wait."""
        return self._tracks.flush(_millis(limit))

    def close(self, limit: float | None = None) -> bool:
        """Send what waits and leave the app, within `limit` seconds. False when values were lost on the way.

        The tracks stay on the timeline. The end of the program and of a `with` block call it.
        """
        self._closed = True
        _open.discard(self)
        return self._tracks.close(_millis(self._limit() if limit is None else limit))

    def __enter__(self) -> "Bench":
        return self

    def __exit__(self, kind: type[BaseException] | None, error: BaseException | None, trace: TracebackType | None) -> None:
        self.close()
        # an error of the block itself says more
        if self._wait is not None and self.dropped and error is None:
            raise LostError(f"values that did not reach the timeline: {self.dropped}, {self.trouble or 'the app took none'}")

    def __repr__(self) -> str:
        state = "closed" if self._closed else "connected" if self.connected else "away"
        return f"<Bench {state}, {self.dropped} dropped>"

    def _limit(self) -> float:
        """How long the end waits where nothing else is said."""
        return CLOSE_WAIT_MAX if self._wait is None else self._wait

    def _log_array(self, name: str, value: Any, unit: str | None, rate: Any, times: Any, at_ns: int | None) -> None:
        numbers = _numbers(name, value)
        if (rate is None) == (times is None):
            raise RefusedError(f"{name!r}: an array goes with a rate, such as rate=1000, or with the times of its values")
        if times is None:
            rows = np.atleast_2d(numbers)
            if rows.ndim > 2:
                raise RefusedError(f"{name!r}: an array has one row of samples, or a row for each channel")
            samples = np.ascontiguousarray(rows.T).reshape(-1)
            self._tracks.log_samples(name, samples, unit, (_hertz(rate), min(rows.shape[0], 2**16 - 1)), at_ns)
            return
        moments = _all_nanos(times)
        if at_ns is not None or numbers.ndim != 1 or moments.shape != numbers.shape or np.any(np.diff(moments) < 0):
            raise RefusedError(f"{name!r}: times are as many as the values, in rising order, and take the place of `at`")
        self._tracks.log_at(name, np.ascontiguousarray(numbers), unit, moments)

    def _warn(self) -> None:
        """Warn the caller of `log` or `line` the first time values were dropped."""
        if self._warned or not self._tracks.dropped:
            return
        with self._lock:
            if self._warned:
                return
            self._warned = True
        text = f"values are dropped: {self.trouble or 'Scopewright takes none'}"
        warnings.warn(text, DroppedWarning, stacklevel=3)


class _Handler(logging.Handler):
    """Puts each record of Python's logging on the track `log`."""

    def __init__(self, bench: Bench, level: int | str) -> None:
        super().__init__(level)
        self._bench = bench
        self.setFormatter(logging.Formatter("%(levelname)s %(name)s: %(message)s"))

    def emit(self, record: logging.LogRecord) -> None:
        if self._bench.closed:
            return
        try:
            self._bench.line(self.format(record))
        except Exception:
            self.handleError(record)


@atexit.register
def _close_all() -> None:
    """Send what waits when the program ends, all benches together within the longest of their limits."""
    benches = list(_open)
    end = time.monotonic() + max((bench._limit() for bench in benches), default=0.0)
    for bench in benches:
        if not bench.close(max(end - time.monotonic(), 0.0)) and bench._wait is not None:
            warnings.warn(f"the program ended before all values were on the timeline: {bench!r}", DroppedWarning, stacklevel=1)


def _fields(name: str, value: Any, depth: int) -> Iterator[tuple[str, Any]]:
    """`value` under `name`, or each field of a struct under a name of its own."""
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        fields: Any = ((field.name, getattr(value, field.name)) for field in dataclasses.fields(value))
    elif isinstance(value, Mapping):
        fields = value.items()
    else:
        yield name, value
        return
    if depth >= FIELDS_DEEP_MAX:
        raise RefusedError(f"{name!r}: the fields of a struct lie at most {FIELDS_DEEP_MAX} deep")
    for field, one in fields:
        if one is not None:
            yield from _fields(f"{name}.{field}", one, depth + 1)


def _single(name: str, value: Any, unit: str | Quantity | None) -> Any:
    """`value` as a float, a text or a quantity."""
    if isinstance(value, enum.Enum):
        return value.name
    if isinstance(value, str) or hasattr(type(value), "__ww_quantity__"):
        return value
    try:
        # bool() is a number here: 0 and 1
        number = float(value)
    except (TypeError, ValueError, OverflowError) as error:
        raise RefusedError(f"{name!r}: a value is a number, a quantity, a text or a struct of these, not {value!r}") from error
    if unit is None:
        return number
    return number * (Quantity(f"1 {unit}") if isinstance(unit, str) else unit)


def _is_array(value: Any) -> bool:
    """Whether `value` is an array: a list, one of numpy or of another package, such as a column of pandas or Polars."""
    if isinstance(value, (list, tuple)):
        return True
    return not isinstance(value, np.generic) and hasattr(value, "__array__") and np.ndim(value) > 0


def _numbers(name: str, value: Any) -> np.ndarray[Any, np.dtype[np.float64]]:
    """The array `value` as floats."""
    try:
        return np.asarray(value, dtype=np.float64)
    except (TypeError, ValueError) as error:
        raise RefusedError(f"{name!r}: an array holds plain numbers of one shape, its unit goes in `unit`") from error


def _symbol(unit: str | Quantity | None) -> str | None:
    """The unit of an array as text."""
    if unit is None or isinstance(unit, str):
        return unit
    number, _, symbol = str(unit).partition(" ")
    if number != "1":
        raise RefusedError(f"the unit of an array is one of it, such as sw.mV, not {unit}")
    return symbol


def _hertz(rate: float | str | Quantity) -> float:
    """A rate in samples a second."""
    if isinstance(rate, str):
        rate = Quantity(rate)
    if hasattr(type(rate), "__ww_quantity__"):
        try:
            return float(rate / _HERTZ)
        except TypeError as error:
            raise RefusedError(f"a rate is in Hz, not {rate}") from error
    return float(rate)


def _millis(seconds: float) -> int:
    """A limit in milliseconds, at most the 49 days a call takes."""
    if not seconds >= 0:
        raise RefusedError(f"a limit is 0 seconds or more, not {seconds}")
    return int(min(seconds * 1000, _WAIT_MS_MAX))


def _nanos(at: Moment) -> int:
    """The moment `at` in nanoseconds since 1970."""
    if isinstance(at, np.datetime64):
        return int(at.astype("datetime64[ns]").astype(np.int64))
    if isinstance(at, datetime):
        if at.tzinfo is None:
            raise RefusedError(f"{at} has no time zone: datetime.now(timezone.utc) has one")
        return (at - _EPOCH) // timedelta(microseconds=1) * 1000
    seconds = float(at)
    # an i64 of nanoseconds ends in 2262: more is a time in milliseconds or nanoseconds
    if not abs(seconds) * 1e9 < 2**63:
        raise RefusedError(f"a moment is seconds since 1970, as time.time() gives them, not {at}")
    return round(seconds * 1e9)


def _all_nanos(times: Any) -> np.ndarray[Any, np.dtype[np.int64]]:
    """The moments `times` in nanoseconds since 1970."""
    moments = np.asarray(times)
    if moments.dtype.kind == "M":
        return np.ascontiguousarray(moments.astype("datetime64[ns]").astype(np.int64))
    return np.array([_nanos(at) for at in moments.reshape(-1).tolist()], dtype=np.int64)
