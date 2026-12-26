"""The Data page: what is listed, grids, files, and names that lead nowhere."""

import numpy as np
import pytest

import scopewright as sw


def test_the_entries_are_listed_by_path(whole):
    expected = {
        "data/maps/level": "grid",
        "data/sweeps/gain": "table",
        "data/sweeps/open": "table",
        "files/dot.png": "picture",
        "files/note.txt": "file",
    }
    assert {entry.path: entry.kind for entry in whole.data} == expected
    assert [entry.path for entry in whole.data.list()] == sorted(expected)
    assert all(entry.problem is None for entry in whole.data)


def test_a_table_whose_writer_went_away_warns(whole):
    with pytest.warns(sw.UnfinishedWarning):
        table = whole.data["data/sweeps/open"]
    assert [note.kind for note in table.notes] == ["unfinished"]


def test_a_grid_is_an_array_of_its_axes(whole):
    grid = whole.data["data/maps/level"]
    assert [(axis.name, axis.unit, len(axis)) for axis in grid.axes] == [("x", "mm", 3), ("y", "mm", 4)]
    np.testing.assert_array_equal(grid.axes[1].places, [0, 1, 3, 10])
    expected = np.add.outer(np.arange(3) * 10.0, np.arange(4))
    expected[1, 2] = np.nan
    cells = grid.read()
    assert (cells.shape, cells.dtype) == ((3, 4), np.float64)
    np.testing.assert_array_equal(cells, expected)
    np.testing.assert_array_equal(grid.read("level"), expected)
    assert grid.quantities == {"level": "dB"}
    with pytest.raises(sw.UnknownNameError):
        grid.read("height")


def test_a_file_is_its_bytes(whole):
    note, dot = whole.data["files/note.txt"], whole.data["files/dot.png"]
    assert note.read() == b"Bench 3, the probe on the left.\n"
    assert (dot.media_type, dot.read()[:4], len(dot)) == ("image/png", b"\x89PNG", len(dot.read()))


def test_a_path_that_leads_nowhere_is_a_key_error(whole):
    with pytest.raises(KeyError):
        whole.data["data/none"]
