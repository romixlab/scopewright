"""Projects that are missing, damaged, cut short or still written: an exception or a warning, never silence."""

import warnings

import pytest

import scopewright as sw


def test_a_project_that_is_not_there(tmp_path):
    with pytest.raises(FileNotFoundError) as told:
        sw.open(tmp_path / "none.wwt")
    assert isinstance(told.value, sw.MissingFileError)
    assert not list(tmp_path.iterdir()), "nothing was made"


def test_a_file_that_is_no_project(tmp_path):
    path = tmp_path / "text.wwt"
    path.write_text("no project at all" * 50)
    with pytest.raises(sw.DamagedError):
        sw.open(path)


def test_a_project_without_its_samples(made):
    project = sw.open(made / "alone" / "made.wwt")
    run = project["first.csv"]
    with pytest.raises(sw.MissingFileError):
        run["ADC"]
    with pytest.warns(sw.DamageWarning, match="not beside the project"):
        assert [track.name for track in run.tracks] == ["CAN"]


def told_of(track):
    """Whether reading all of `track` tells of damage."""
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        try:
            track.samples().raw
        except sw.DamagedError:
            return True
    return any(issubclass(warning.category, sw.DamageWarning) for warning in caught)


def test_a_wrong_byte_is_told(made):
    run = sw.open(made / "flipped" / "made.wwt")["first.csv"]
    assert [told_of(run[name]) for name in ("ADC", "Stereo")].count(True) == 1


def test_a_project_cut_short(made):
    with pytest.raises((sw.ScopewrightError, sw.ScopewrightWarning)):
        # warnings are errors in these tests, so either way it is told
        sw.open(made / "cut" / "made.wwt")


def test_a_run_still_written(made):
    with pytest.warns(sw.UnfinishedWarning):
        project = sw.open(made / "written" / "made.wwt")
    [run] = [run for run in project if not run.finished]
    with pytest.warns(sw.UnfinishedWarning):
        samples = run["ADC"].samples()
    assert len(samples.raw) == 10_000
    assert len(run["ADC"].samples(0, 10)) == 10_000
    with pytest.raises(sw.UnfinishedError):
        run["ADC"].samples(0, 11)


def test_reading_writes_nothing(made):
    folder = made / "whole"

    def state():
        return {path: path.stat().st_mtime_ns for path in folder.rglob("*")}

    before = state()
    project = sw.open(folder / "made.wwt")
    project["first.csv"]["Stereo"].samples().scaled()
    project["first.csv"]["CAN"].events()
    del project
    assert state() == before
