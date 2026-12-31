"""The made projects the tests read, written by the Rust side once for each session of tests, and the app they connect to."""

import json
import shutil
import signal
import subprocess
import tempfile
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


class App:
    """The app's command API without a window, where a program of this process looks for the app."""

    def __init__(self, binary):
        self.binary = binary
        self.process = None

    def start(self):
        self.process = subprocess.Popen([self.binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        assert self.process.stdout.readline() == "ready\n"

    def ask(self, question):
        self.process.stdin.write(f"{question}\n")
        self.process.stdin.flush()
        return json.loads(self.process.stdout.readline())

    def tracks(self):
        """Every track by its name."""
        return {track["name"]: track for track in self.ask("tracks")}

    def numbers(self, name):
        return [number for _, number in self.tracks()[name]["numbers"]]

    def lines(self, name):
        return [line for _, line in self.tracks()[name]["items"]]

    def pause(self):
        self.process.send_signal(signal.SIGSTOP)

    def go_on(self):
        self.process.send_signal(signal.SIGCONT)

    def kill(self):
        """Ends it as a crash does, whatever state it is in."""
        if self.process is not None:
            self.process.kill()
            self.process.communicate()
            self.process = None


@pytest.fixture(scope="session")
def app_binary():
    command = ["cargo", "build", "--locked", "--quiet", "--package", "sw_app_testkit", "--message-format=json"]
    built = subprocess.run(command, cwd=WORKSPACE, check=True, stdout=subprocess.PIPE, text=True).stdout
    made = [json.loads(line).get("executable") for line in built.splitlines() if line.startswith("{")]
    return [path for path in made if path and Path(path).stem == "sw_app_testkit"][-1]


@pytest.fixture
def away(app_binary, monkeypatch):
    """An app that is not started yet, and where to look for it."""
    # a socket's path has at most about 100 bytes, which pytest's own folders may pass
    folder = tempfile.mkdtemp(prefix="sw")
    monkeypatch.setenv("WW_RUNTIME_DIR", folder)
    for name in ("SCOPEWRIGHT_TILE", "SCOPEWRIGHT_WINDOW"):
        monkeypatch.delenv(name, raising=False)
    app = App(app_binary)
    yield app
    app.kill()
    shutil.rmtree(folder, ignore_errors=True)


@pytest.fixture
def app(away):
    """A running app."""
    away.start()
    return away
