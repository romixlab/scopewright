"""Events and tables: numpy columns, and the Arrow stream in each reader that takes one."""

import numpy as np
import pandas as pd
import polars as pl
import pyarrow as pa
import pytest

import scopewright as sw

FRAMES = 21  # twenty in time and the late one
LATE_AT = 3  # its row, by its start


@pytest.fixture
def events(run):
    return run["CAN"].events()


def ids():
    expected = list(range(20))
    expected.insert(LATE_AT, 0x7FF)
    return expected


def test_events_are_columns(events):
    assert len(events) == FRAMES
    assert events.names[:2] == ["start", "duration"]
    assert {"id", "extended", "length", "data", "kind"} <= set(events.names)
    assert events.units["length"] == "B"
    assert (events["start"].dtype, events["id"].dtype) == (np.dtype("timedelta64[ns]"), np.dtype("int64"))
    np.testing.assert_array_equal(events["id"], ids())
    assert events["start"][LATE_AT] == np.timedelta64(250, "ms")
    assert events["duration"][0] == np.timedelta64(100, "us")
    assert np.isnat(events["duration"][-1])
    assert events["data"][2] == b"\x00\x01"
    assert set(events.numpy()) == set(events.names)
    with pytest.raises(sw.UnknownNameError, match="length"):
        events["size"]


def test_a_span_takes_the_events_that_start_in_it(run):
    assert list(run["CAN"].events("100 ms", "300 ms")["id"]) == [1, 2, 0x7FF]
    none = run["CAN"].events(0.001, 0.002)
    assert (len(none), "id" in none.names) == (0, True)


def test_polars_takes_the_events(events):
    frame = pl.DataFrame(events)
    assert frame.columns == events.names
    assert frame["id"].to_list() == ids()
    assert frame.schema["start"] == pl.Duration("ns")
    assert frame.schema["data"] == pl.Binary
    assert frame["duration"].null_count() == 1


def test_pyarrow_takes_the_events(events):
    table = pa.table(events)
    assert table.num_rows == FRAMES
    assert table.schema.field("duration").type == pa.duration("ns")
    assert table.schema.field("length").metadata[b"unit"] == b"B"
    assert table["id"].to_pylist() == ids()
    assert pa.schema(events) == table.schema
    # each call gives a stream of its own
    assert pa.table(events) == table


def test_pandas_takes_the_events(events):
    frame = pa.table(events).to_pandas()
    assert list(frame["id"]) == ids()
    assert frame["start"].dtype == np.dtype("timedelta64[ns]")
    assert frame["duration"].isna().sum() == 1
    assert list(pd.DataFrame(events.numpy())["id"]) == ids()


def test_a_stream_nobody_reads_is_dropped(events):
    capsule = events.__arrow_c_stream__()
    assert "arrow_array_stream" in repr(capsule)
    del capsule


def test_a_table_is_columns(whole):
    table = whole.data["data/sweeps/gain"]
    assert (len(table), table.names) == (6, ["frequency", "gain", "remark", "day"])
    assert table.units == {"frequency": "Hz", "gain": "dB"}
    assert table.conditions == {"supply": (3.3, "V"), "board": "B3"}
    rows = table.read()
    np.testing.assert_array_equal(rows["gain"], [0, -0.5, np.nan, -1.5, -2, -2.5])
    assert list(rows["remark"]) == ["row 0", "row 1", "row 2", None, "row 4", "row 5"]
    assert rows["day"][0] == np.datetime64("2026-12-01T12:00")
    frame = pl.DataFrame(rows)
    assert frame["gain"].null_count() == 1
    assert frame.schema["day"] == pl.Datetime("ns", "UTC")
    assert table.read(["gain"]).names == ["gain"]
    with pytest.raises(sw.ScopewrightError):
        table.read(["loss"])
