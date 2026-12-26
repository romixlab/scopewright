"""Runs, tracks, samples and summaries against the numbers sw_py_testkit writes."""

import threading
from datetime import timedelta
from fractions import Fraction

import numpy as np
import pytest

import scopewright as sw

RATE = 1000
SAMPLES = 30_000
FIRST = 10_000  # samples before the gap
GAP = 0.5  # seconds
WORTH = 2**-10
STARTED = 1_796_126_400_000_000_000


def numbers(start, stop):
    """The samples `start` to `stop` as sw_py_testkit's `number` makes them."""
    x = np.arange(start, stop, dtype=np.uint64) * 2654435761 % 2**32
    return (((x ^ (x >> 15)) >> 16).astype(np.int64) - 32768).astype(np.int16)


def test_a_project_lists_its_runs(whole):
    assert [run.name for run in whole.runs] == ["first.csv", "again.csv", "again.csv"]
    assert [run.name for run in whole] == [run.name for run in whole.runs]
    assert len(whole) == 3
    assert whole.notes == []
    first = whole["first.csv"]
    assert (first.kind, first.tape, first.finished, first.started_ns) == ("file", "morning", True, STARTED)


def test_a_name_that_is_there_twice_is_told(whole):
    with pytest.raises(sw.AmbiguousNameError, match=r"^2 runs are named .*runs\[1\].*runs\[2\]"):
        whole["again.csv"]
    values = [run.tracks[0].samples().raw[0] for run in whole.runs[1:]]
    assert values == [0, 1]


def test_a_name_nothing_has_is_a_key_error(whole):
    with pytest.raises(KeyError) as told:
        whole["second"]
    assert isinstance(told.value, sw.UnknownNameError)
    assert "first.csv" in str(told.value)


def test_a_run_lists_its_tracks(run):
    assert [(track.name, track.kind) for track in run] == [("ADC", "samples"), ("Stereo", "samples"), ("CAN", "events")]
    adc = run["ADC"]
    assert (adc.rate, adc.dtype, adc.channels, adc.unit) == (Fraction(RATE), np.dtype("int16"), ["Level"], "")
    assert run["CAN"].dimensions == {"bus": "can0"}
    assert adc.run.name == run.name


def test_samples_come_as_recorded_and_the_gap_is_told(run):
    with pytest.warns(sw.GapWarning):
        samples = run["ADC"].samples()
    assert len(samples) == SAMPLES
    assert samples.raw.dtype == np.int16
    assert samples.raw.shape == (SAMPLES,)
    np.testing.assert_array_equal(samples.raw, numbers(0, SAMPLES))
    assert samples.raw is samples.raw
    [gap] = samples.gaps
    assert (gap.index, gap.start_ns, gap.duration_ns) == (FIRST, FIRST * 10**9 // RATE, int(GAP * 1e9))
    assert [note.kind for note in samples.notes] == ["gap"]


def test_scaled_samples_are_float32_in_the_unit(run):
    samples = run["ADC"].samples(0, 1)
    scaled = samples.scaled()
    assert (scaled.dtype, samples.unit, samples.rate) == (np.float32, "", Fraction(RATE))
    np.testing.assert_array_equal(scaled, numbers(0, RATE).astype(np.float32) * np.float32(WORTH))


def test_the_times_step_over_the_gap(run):
    with pytest.warns(sw.GapWarning):
        times = run["ADC"].samples(9.999, 10.501).times()
    np.testing.assert_array_equal(times, [9.999, 10.5])


@pytest.mark.parametrize(
    ("start", "stop"),
    [(0.002, 0.005), ("2 ms", "5 ms"), (timedelta(milliseconds=2), timedelta(milliseconds=5)), (np.float64(0.002), 0.005)],
)
def test_a_time_is_written_in_many_ways(run, start, stop):
    samples = run["ADC"].samples(start, stop)
    assert samples.start_ns == 2_000_000
    np.testing.assert_array_equal(samples.raw, numbers(2, 5))
    assert samples.gaps == []


class Quantity:
    """The part of `wire_weaver.Quantity` the package reads."""

    origin = None

    def __init__(self, si, **dim):
        self.si, self.dim = si, dim

    def to_si(self):
        return self.si


def test_a_quantity_of_time_is_a_time_and_no_other_is(run):
    np.testing.assert_array_equal(run["ADC"].samples(Quantity(0.002, s=1), Quantity(0.005, s=1)).raw, numbers(2, 5))
    with pytest.raises(sw.RefusedError):
        run["ADC"].samples(Quantity(0.002, V=1))


@pytest.mark.parametrize("wrong", ["2 V", "soon", float("nan"), float("inf"), 1e300, timedelta.max])
def test_what_is_no_time_is_refused(run, wrong):
    with pytest.raises(ValueError):
        run["ADC"].samples(wrong)


def test_a_time_of_another_type_is_a_type_error(run):
    with pytest.raises(TypeError):
        run["ADC"].samples([1])


def test_channels_come_a_row_each(run):
    track = run["Stereo"]
    samples = track.samples()
    ramp = np.arange(1000, dtype=np.float32)
    assert (samples.raw.shape, samples.raw.dtype, samples.raw.flags.c_contiguous) == ((2, 1000), np.float32, True)
    np.testing.assert_array_equal(samples.raw, [ramp, -ramp])
    second = track.channels[1]
    for channels in ([1], [second]):
        one = track.samples(channels=channels)
        assert one.channels == [second]
        np.testing.assert_array_equal(one.raw, -ramp)
    for wrong in ([2], ["none"]):
        with pytest.raises(sw.RefusedError):
            track.samples(channels=wrong)


def test_an_empty_span_is_empty_arrays(run):
    samples = run["ADC"].samples(1, 1)
    assert (len(samples), samples.raw.shape, samples.scaled().shape, samples.start_ns) == (0, (0,), (0,), None)
    assert samples.raw.dtype == np.int16


def test_many_threads_read_one_track(run):
    track, read = run["ADC"], [None] * 8

    def work(at):
        read[at] = track.samples(at, at + 1).raw

    threads = [threading.Thread(target=work, args=(at,)) for at in range(8)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    np.testing.assert_array_equal(np.concatenate(read), numbers(0, 8 * RATE))


def test_an_overview_holds_the_reach_of_the_samples(run):
    with pytest.warns(sw.GapWarning):
        overview = run["ADC"].overview(305)
    assert (len(overview), overview.min.shape, overview.max.shape, overview.unit) == (305, (305,), (305,), "")
    with pytest.warns(sw.GapWarning):
        samples = run["ADC"].samples()
    # the middle of each sample, so rounding never moves one to a neighbour
    points = np.searchsorted(overview.times, samples.times() + 0.5 / RATE, side="right") - 1
    values = samples.scaled()
    assert (overview.min[points] <= values).all()
    assert (values <= overview.max[points]).all()
    middle = np.searchsorted(overview.times, FIRST / RATE + GAP / 2) - 1
    assert np.isnan(overview.min[middle])


def test_a_call_that_does_not_fit_the_track_is_refused(run):
    with pytest.raises(sw.RefusedError):
        run["CAN"].samples()
    with pytest.raises(sw.RefusedError):
        run["ADC"].events()
    with pytest.raises(sw.RefusedError):
        run["ADC"].samples(5, 2)
    with pytest.raises(sw.TooMuchError):
        run["ADC"].overview(2**40)
