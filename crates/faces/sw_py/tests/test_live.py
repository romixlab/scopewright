"""Values of a program on the timeline of the real command API, served without a window."""

import asyncio
import enum
import logging
import runpy
import subprocess
import sys
import threading
import time
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone

import numpy as np
import pytest
from test_stubs import BLOCKS, PACKAGE

import scopewright as sw

# seconds after which what never comes fails its test
WAIT_MAX = 20
LIVE_BLOCKS = [block for block in BLOCKS if "sw.open(" not in block]


def until(what, ready):
    end = time.monotonic() + WAIT_MAX
    while not ready():
        assert time.monotonic() < end, f"never: {what}"
        time.sleep(0.005)


@pytest.fixture
def bench(app):
    with sw.live("supply test") as bench:
        yield bench


def told(bench):
    """Waits until the app has all of it."""
    assert bench.flush(WAIT_MAX), bench.trouble


def test_the_three_lines(app, bench):
    bench.log("setpoint", 3.3 * sw.V)
    bench.log("state", "ramping")
    told(bench)
    tracks = app.tracks()
    assert (tracks["setpoint"]["kind"], tracks["setpoint"]["unit"], app.numbers("setpoint")) == ("State", "V", [3.3])
    assert "ramping" in app.lines("state")[0]
    assert any(name.startswith("supply test") for name in app.ask("actors"))
    assert bench.dropped == 0 and bench.trouble is None and bench.connected


class OfAnotherModule:
    """A quantity of the package `wire_weaver`: 3300 mV."""

    def __ww_quantity__(self):
        return 3300, 1, 1000, "Volt", None, (0.0, 1.0)


@pytest.mark.parametrize(
    ("value", "unit"), [(3300 * sw.mV, None), (3.3, "V"), (3300, sw.mV), (np.float32(3300), "mV"), (OfAnotherModule(), None)]
)
def test_a_number_with_a_unit_however_it_is_written(app, bench, value, unit):
    bench.log("rail", 1 * sw.V)
    bench.log("rail", value, unit=unit)
    told(bench)
    assert app.numbers("rail") == [1, 3.3]


def test_the_first_value_fixes_the_unit(app, bench):
    bench.log("rail", 1 * sw.V)
    for wrong in (1 * sw.A, 1.0):
        with pytest.raises(sw.RefusedError, match="rail"):
            bench.log("rail", wrong)
    bench.log("rail", 2 * sw.V)
    told(bench)
    assert app.numbers("rail") == [1, 2]


class Mode(enum.Enum):
    RAMP = 1


@dataclass
class Terms:
    p: float
    i: float


@dataclass
class Step:
    mode: Mode
    volts: sw.Quantity
    pid: Terms = field(default_factory=lambda: Terms(0.5, 0.25))
    note: str | None = None


def test_a_struct_is_a_group_at_one_time(app, bench):
    bench.log("step", Step(Mode.RAMP, 5 * sw.V))
    bench.log("table", {"on": True, "count": np.int64(3)})
    told(bench)
    tracks = app.tracks()
    assert set(tracks) == {"step.mode", "step.volts", "step.pid.p", "step.pid.i", "table.on", "table.count"}
    assert "RAMP" in app.lines("step.mode")[0]
    assert app.numbers("table.on") == [1] and app.numbers("table.count") == [3]
    times = {track["items"][0][0] for name, track in tracks.items() if name.startswith("step.")}
    assert len(times) == 1


def test_an_array_with_a_rate_is_samples_without_a_gap(app, bench):
    wave = np.arange(40_000, dtype=np.int16)
    bench.log("wave", wave, unit="mV", rate=1 * sw.kHz)
    bench.log("wave", wave[:10], unit="mV", rate=1000)
    told(bench)
    track = app.tracks()["wave"]
    assert (track["kind"], track["unit"], len(track["numbers"])) == ("Series", "V", 40_010)
    times, numbers = np.array(track["numbers"]).T
    np.testing.assert_allclose(numbers, np.concatenate([wave, wave[:10]]) / 1000)  # told without the prefix
    assert times[-1] - times[0] == pytest.approx(40_009 * 1e6)


def test_two_dimensions_have_a_row_for_each_channel(app, bench):
    bench.log("stereo", [[1, 2, 3], [-1, -2, -3]], rate=1000)
    told(bench)
    assert app.numbers("stereo") == [1, 2, 3]


def test_an_array_with_times_lies_at_them(app, bench):
    now = datetime.now(timezone.utc)
    moments = [now, now + timedelta(milliseconds=2), now + timedelta(milliseconds=5)]
    bench.log("rail", [1, 2, 3], unit="V", times=moments)
    bench.log("other", np.array([1.0, 2.0]), times=np.array([at.replace(tzinfo=None) for at in moments[1:]], "datetime64[ns]"))
    told(bench)
    first, second, third = (at for at, _ in app.tracks()["rail"]["numbers"])
    assert (second - first, third - first) == (2_000_000, 5_000_000)
    assert [at for at, _ in app.tracks()["other"]["numbers"]] == [second, third]


def test_a_time_given_before_the_last_value_is_refused(app, bench):
    now = time.time()
    bench.log("x", 1, at=now)
    with pytest.raises(sw.RefusedError, match="before the last value"):
        bench.log("x", 2, at=now - 1)


@pytest.mark.parametrize(
    ("value", "more"),
    [
        (object(), {}),
        ([1, 2], {}),
        ([1, 2], {"rate": 1000, "times": [1, 2]}),
        ([1, 2], {"times": [2, 1]}),
        ([1, 2], {"times": [1]}),
        ([[1], [1, 2]], {"rate": 1}),
        ([1, 2], {"rate": 5 * sw.V}),
        ([1, 2], {"rate": 0}),
        ([1, 2], {"rate": 1000, "unit": 2 * sw.V}),
        (np.zeros((17, 4)), {"rate": 1000}),
        (1, {"rate": 1000}),
        (1, {"at": time.time_ns()}),
        (1, {"at": datetime(2026, 1, 1)}),
        (1, {"unit": "furlongs"}),
    ],
)
def test_what_does_not_fit_is_refused(app, bench, value, more):
    with pytest.raises(sw.RefusedError):
        bench.log("x", value, **more)
    told(bench)
    assert app.tracks() == {}


def test_a_line_and_the_logging_of_python(app, bench):
    log = logging.getLogger("test_live.load")
    handler = bench.handler()
    log.addHandler(handler)
    try:
        bench.line("the load is on")
        log.warning("the limit of %s A is reached", 2)
    finally:
        log.removeHandler(handler)
    told(bench)
    first, second = app.lines("log")
    assert "the load is on" in first
    assert "WARNING test_live.load: the limit of 2 A is reached" in second
    assert app.tracks()["log"]["kind"] == "Points"


def test_threads_and_coroutines_share_a_bench(app, bench):
    def count(name):
        for number in range(200):
            bench.log(name, number)

    async def both():
        await asyncio.gather(asyncio.to_thread(count, "a"), asyncio.to_thread(count, "b"))
        bench.log("done", 1)

    thread = threading.Thread(target=count, args=("c",))
    thread.start()
    asyncio.run(both())
    thread.join()
    told(bench)
    for name in "abc":
        assert app.numbers(name) == list(range(200))


def test_without_the_app_it_says_to_start_it(away):
    with pytest.raises(sw.NotConnectedError, match="start the app first"):
        sw.live("supply test")
    with pytest.raises(ConnectionError):
        sw.record("supply test")


def test_live_goes_on_when_the_app_is_closed_and_started_again(app):
    bench = sw.live("supply test")
    bench.log("x", 1)
    told(bench)
    app.kill()
    until("the program sees that the app is gone", lambda: not bench.connected)
    with pytest.warns(sw.DroppedWarning):
        bench.log("x", 2)
    bench.log("x", 3)
    assert bench.dropped == 2

    app.start()
    until("the program is back", lambda: bench.connected)
    bench.log("x", 4)
    told(bench)
    assert "2 values dropped" in app.lines("x")[0]
    assert "connected again" in app.lines("log")[0]
    assert bench.dropped == 2
    assert bench.close()


def test_record_waits_for_the_app_and_misses_nothing(app):
    with sw.record("load step", wait=WAIT_MAX) as bench:
        bench.log("x", 1)
        told(bench)
        app.kill()
        until("the program sees that the app is gone", lambda: not bench.connected)
        waits = threading.Thread(target=bench.log, args=("x", 2))
        waits.start()
        app.start()
        waits.join()
        told(bench)
        assert app.numbers("x") == [2]
        assert bench.dropped == 0


def test_record_fails_at_its_limit(app):
    bench = sw.record("load step", wait=0.05)
    app.kill()
    until("the program sees that the app is gone", lambda: not bench.connected)
    with pytest.raises(sw.WaitedError):
        bench.log("x", 1)
    with pytest.raises(TimeoutError):
        bench.line("still nobody")


def test_a_block_that_lost_values_says_so(app):
    with pytest.raises(sw.LostError, match="did not reach the timeline: 1"), sw.record("load step", wait=0.05) as bench:
        app.pause()
        bench.log("x", 1)


def test_a_slow_app_costs_live_values_and_no_time(app):
    bench = sw.live("supply test")
    bench.log("wave", np.zeros(1), rate=1000)
    told(bench)
    app.pause()
    # more than waits for the app at once, in three calls: a queue that is full takes no more
    with pytest.warns(sw.DroppedWarning):
        for _ in range(3):
            bench.log("wave", np.ones(300_000), rate=1000)
    assert bench.dropped >= 300_000
    assert not bench.flush(0.05)
    app.go_on()
    told(bench)
    assert "dropped" in bench.trouble or "slower" in bench.trouble
    bench.log("wave", np.ones(1), rate=1000)
    told(bench)
    assert any("wave: " in line and "dropped" in line for line in app.lines("log"))
    bench.close()


def test_a_closed_bench_refuses_values_and_its_handler_is_quiet(app):
    bench = sw.live("supply test")
    handler = bench.handler()
    assert bench.close() and bench.closed
    with pytest.raises(sw.RefusedError, match="closed"):
        bench.log("x", 1)
    handler.emit(logging.LogRecord("x", logging.INFO, "", 0, "late", None, None))


def test_the_end_of_a_program_sends_what_waits(app):
    program = "import scopewright as sw\nbench = sw.live('short')\nfor n in range(1000): bench.log('x', n)"
    subprocess.run([sys.executable, "-c", program], check=True, timeout=WAIT_MAX)
    assert app.numbers("x") == list(range(1000))


def test_the_end_of_a_program_does_not_wait_for_a_stuck_app(app):
    program = "import scopewright as sw\nbench = sw.live('short')\nprint(flush=True)\ninput()\nbench.log('x', 1)"
    with subprocess.Popen([sys.executable, "-c", program], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as running:
        running.stdout.readline()
        app.pause()
        running.communicate("\n", timeout=WAIT_MAX)
        assert running.returncode == 0


@pytest.mark.parametrize("example", LIVE_BLOCKS, ids=["three-lines", "logging", "record"])
def test_the_examples_of_the_readme_run(app, example):
    names = {}
    before = list(logging.getLogger().handlers)
    try:
        exec(compile(example, "README.md", "exec"), names)
        assert names["bench"].dropped == 0
        names["bench"].close()
    finally:
        logging.getLogger().handlers[:] = before
    assert app.tracks()


@pytest.mark.parametrize(
    ("example", "arguments", "tracks"),
    [
        ("supply_test.py", ["--readings", "3"], {"state", "setpoint", "rail", "log"}),
        ("pid_loop.py", ["--steps", "20"], {"heater.setpoint", "heater.measured", "heater.power", "heater.pid.p"}),
    ],
)
def test_the_whole_programs_run(app, monkeypatch, example, arguments, tracks):
    monkeypatch.setattr(sys, "argv", [example, *arguments])
    runpy.run_path(str(PACKAGE / "examples" / example), run_name="__main__")
    assert tracks <= set(app.tracks())


def test_a_quantity_calculates_with_its_unit():
    assert 3.3 * sw.V == 3300 * sw.mV == sw.Quantity("3.3 V")
    assert str(sw.V * sw.A) == "1 W"
    assert (5 * sw.V / (2 * sw.A)).symbol == "Ω"
    assert float(3300 * sw.mV / sw.V) == pytest.approx(3.3)
    assert (3300 * sw.mV).number == pytest.approx(3.3)
    assert 1 * sw.V < 1500 * sw.mV
    assert sum([1 * sw.V, 500 * sw.mV]) == 1.5 * sw.V
    assert 1 * sw.V != 1 * sw.A
    with pytest.raises(sw.RefusedError):
        sw.V + sw.A
    with pytest.raises(TypeError):
        float(sw.V)
    with pytest.raises(TypeError):
        np.ones(3) * sw.V


def test_a_quantity_of_time_is_a_time_of_a_run(run):
    span = run["ADC"].samples(2 * sw.ms, 5 * sw.ms)
    np.testing.assert_array_equal(span.raw, run["ADC"].samples(0.002, 0.005).raw)
    with pytest.raises(sw.RefusedError):
        run["ADC"].samples(2 * sw.V)
