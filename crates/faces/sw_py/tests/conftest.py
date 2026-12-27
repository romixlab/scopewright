"""The made projects the tests read, written by the Rust side once for each session of tests."""

import subprocess
from pathlib import Path

import pytest

import scopewright as sw

WORKSPACE = Path(__file__).parents[4]


@pytest.fixture(scope="session")
def made(tmp_path_factory):
    """The folder of the made projects: `made / case / "made.wwt"`."""
    folder = tmp_path_factory.mktemp("made")
    command = ["cargo", "run", "--locked", "--quiet", "--package", "sw_py_testkit", "--", str(folder)]
    subprocess.run(command, cwd=WORKSPACE, check=True)
    return folder


@pytest.fixture
def whole(made):
    return sw.open(made / "whole" / "made.wwt")


@pytest.fixture
def run(whole):
    return whole["first.csv"]
