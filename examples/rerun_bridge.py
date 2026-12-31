# /// script
# requires-python = ">=3.10"
# dependencies = ["rerun-sdk==0.47.*", "numpy>=1.23"]
# ///
"""Moves the playheads of Scopewright and of the Rerun viewer together.

    uv run examples/rerun_bridge.py                 # the project in front, the timeline "utc"
    uv run examples/rerun_bridge.py --project 2 --timeline robot_time

Both programs run on this PC. `examples/to_rerun.py` sends tracks of a project to the viewer on the timeline "utc".
A timeline of timestamps is joined by the date of the session's time 0, a timeline of durations as the session's time.

- Scopewright to Rerun: the viewer pauses and goes to the playhead where it rests. It does not follow while Scopewright
  plays, and jumps when that stops.
- Rerun to Scopewright: Scopewright takes a time only from a program the person follows. Until then it refuses, and the
  bridge goes on one way.

Both are asked for their time, as the viewer does not tell of a change: 30 times a second while one moves, else 5 times.

The bridge reaches Scopewright by the socket for agents (setting `mcp.socket`) and the desktop viewer by its gRPC port.
A viewer in the browser has no such port. Ctrl+C ends the bridge; so does closing either program. Linux and macOS.

The Rerun viewer sends usage data unless `rerun analytics disable` was run once.
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import socket
import sys
import tempfile
import time
from decimal import Decimal
from pathlib import Path
from typing import Any

import numpy as np
import rerun as rr

WINDOWS_MAX = 8
STEP_S = 1 / 30  # the shortest time between two changes
REST_S = 0.2  # between two looks while both rest
MOVING_S = 1.0  # a playhead counts as moving for so long after its last change
REFUSED_S = 1.0  # between two tries while Scopewright refuses
CALL_S = 10.0  # the longest wait for an answer

NS_IN = {"ns": 1, "us": 10**3, "µs": 10**3, "ms": 10**6, "s": 10**9}


class Ended(Exception):
    """One side is gone; the text says which."""


def ns_of(text: str) -> int:
    """The nanoseconds of a time as Scopewright writes it, such as `"1.5 s"`."""
    number, unit = text.split()
    return int(Decimal(number) * NS_IN[unit])


def text_of(ns: int) -> str:
    """A time as Scopewright reads it, exact to the nanosecond."""
    whole, rest = divmod(abs(ns), 10**9)
    return f"{'-' if ns < 0 else ''}{whole}.{rest:09} s"


class Scopewright:
    """One project in a running Scopewright, over the socket for agents: a JSON-RPC message per line."""

    def __init__(self, stream: socket.socket, project: int | None) -> None:
        stream.settimeout(CALL_S)
        self._stream = stream
        self._lines = stream.makefile("rb")
        self._last_id = 0
        client = {"name": "rerun-bridge", "version": "1"}
        self._request("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client})
        self._send({"method": "notifications/initialized"})
        self.project, self.name = self._choose(project)

    def close(self) -> None:
        """Ends the connection."""
        self._lines.close()
        self._stream.close()

    def playhead(self) -> int | None:
        """Where the playhead rests, in ns of the session; `None` before it was ever set."""
        at = self._view("query", "view.get", {})["Ok"]["cursors"]["playhead"]
        return None if at is None else ns_of(at)

    def zero(self) -> int:
        """The session's time 0, in ns since 1970 UTC."""
        for session in self._sessions():
            if session["id"] == self.project:
                return ns_of(session["zero"])
        raise Ended("The project was closed.")

    def move(self, at_ns: int) -> str | None:
        """Puts the playhead at a time of the session. Answers with the reason when Scopewright refuses."""
        answer = self._view("execute", "view.set_cursor", {"cursor": "Playhead", "at": text_of(at_ns)})
        if "Err" not in answer:
            return None
        return answer["Err"] if isinstance(answer["Err"], str) else json.dumps(answer["Err"])

    def _sessions(self) -> list[dict[str, Any]]:
        return self._tool("query", {"path": "session.list"})

    def _choose(self, project: int | None) -> tuple[int, str]:
        sessions = self._sessions()
        for session in sessions:
            if session["id"] == project or (project is None and session["in_front"]):
                return session["id"], session["name"]
        known = ", ".join(f"{s['id']} ({s['name']})" for s in sessions) or "none"
        raise Ended(f"No such project is open in Scopewright. Open: {known}")

    def _view(self, tool: str, path: str, args: dict[str, Any]) -> dict[str, Any]:
        return self._tool(tool, {"path": path, "args": args, "project": self.project})

    def _tool(self, name: str, arguments: dict[str, Any]) -> Any:
        result = self._request("tools/call", {"name": name, "arguments": arguments})
        text = result["content"][0]["text"]
        if result.get("isError"):
            raise Ended(f"Scopewright: {text}")
        return json.loads(text)

    def _request(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        self._last_id += 1
        self._send({"id": self._last_id, "method": method, "params": params})
        while True:
            try:
                line = self._lines.readline()
            except TimeoutError as error:
                raise Ended("Scopewright does not answer.") from error
            except OSError as error:
                raise Ended("Scopewright was closed.") from error
            if not line:
                raise Ended("Scopewright was closed.")
            message = json.loads(line)
            if message.get("id") != self._last_id:
                continue  # a notification
            if "result" not in message:
                raise Ended(f"Scopewright: {message.get('error')}")
            return message["result"]

    def _send(self, message: dict[str, Any]) -> None:
        try:
            self._stream.sendall(json.dumps({"jsonrpc": "2.0", **message}).encode() + b"\n")
        except OSError as error:
            raise Ended("Scopewright was closed.") from error


class Viewer:
    """One timeline of the desktop viewer of Rerun."""

    def __init__(self, url: str, timeline: str) -> None:
        self.timeline = timeline
        self._viewer = self._ask(lambda: rr.Viewer.connect(url))
        self._recording: str | None = None
        self.is_date = True
        """Whether the timeline holds dates, not durations."""

    def time(self) -> int | None:
        """Where the viewer stands on the timeline, in ns. `None` while it shows another one or has none."""
        state = self._ask(self._viewer.get_state)
        having = [r for r in state.recordings if any(t.name == self.timeline for t in r.timelines)]
        # the one on screen, else the one opened last
        chosen = next((r for r in having if r.store_id == state.active_recording), having[-1] if having else None)
        self._recording = chosen.store_id if chosen else None
        if chosen is None:
            return None
        kind = next(t.time_type for t in chosen.timelines if t.name == self.timeline)
        if kind == "sequence":
            raise Ended(f'The timeline "{self.timeline}" counts steps and has no times.')
        self.is_date = kind == "timestamp"
        return chosen.current_time if chosen.current_timeline == self.timeline else None

    @property
    def is_ready(self) -> bool:
        """Whether a recording with the timeline was open at the last look."""
        return self._recording is not None

    def move(self, at_ns: int) -> None:
        """Pauses the viewer at a time of the timeline."""
        at = {"timestamp": np.datetime64(at_ns, "ns")} if self.is_date else {"duration": np.timedelta64(at_ns, "ns")}
        self._ask(lambda: self._viewer.set_time(self.timeline, **at, play_state="paused", recording=self._recording))

    @staticmethod
    def _ask(call: Any) -> Any:
        try:
            return call()
        except (ConnectionError, RuntimeError) as error:
            raise Ended(f"The Rerun viewer does not answer: {error}") from error


class Bridge:
    """Carries each move of one playhead to the other.

    It keeps the last time known of each side. Only a time that differs from it is a move of the person, so what the
    bridge set itself never comes back.
    """

    def __init__(self, scopewright: Scopewright, viewer: Viewer) -> None:
        self._scopewright = scopewright
        self._viewer = viewer
        self._own: int | None = None  # of Scopewright, in ns of the session
        self._theirs: int | None = None  # of Rerun, in ns of its timeline
        self._pending = False  # their time is still to be carried over
        self._moved_at = -MOVING_S
        self._refused_at = -REFUSED_S
        self._was_refused = False
        self._was_ready: bool | None = None

    def run(self) -> None:
        """Runs until one side ends."""
        while True:
            started = time.monotonic()
            self._step(started)
            is_moving = self._pending or started - self._moved_at < MOVING_S
            pause = STEP_S if is_moving else REST_S
            time.sleep(max(0.0, started + pause - time.monotonic()))

    def _step(self, now: float) -> None:
        """At most one change of one side. Where both moved, Scopewright wins."""
        own, theirs = self._scopewright.playhead(), self._viewer.time()
        self._tell_ready()
        if not self._viewer.is_ready:
            return
        if own is not None and own != self._own:
            self._own, self._pending, self._moved_at = own, False, now
            self._theirs = own + self._zero()
            self._viewer.move(self._theirs)
            return
        if theirs is not None and theirs != self._theirs:
            self._theirs, self._pending, self._moved_at = theirs, True, now
        if self._pending and now - self._refused_at >= REFUSED_S:
            self._pending = False
            self._carry_back(self._theirs - self._zero(), now)

    def _zero(self) -> int:
        """The session's time 0 on the timeline of the viewer."""
        return self._scopewright.zero() if self._viewer.is_date else 0

    def _carry_back(self, at_ns: int, now: float) -> None:
        refused = self._scopewright.move(at_ns)
        if refused is None:
            self._own = at_ns
            if self._was_refused:
                print("Scopewright follows now: both ways.", flush=True)
            self._was_refused = False
            return
        self._refused_at = now
        if not self._was_refused:
            why = "you do not follow this program there" if refused == "NotFollowed" else refused
            print(f"Scopewright does not take the time of Rerun ({why}). One way until then.", flush=True)
        self._was_refused = True

    def _tell_ready(self) -> None:
        if self._viewer.is_ready == self._was_ready:
            return
        self._was_ready = self._viewer.is_ready
        name = self._viewer.timeline
        print(f'Joined on "{name}".' if self._was_ready else f'Waiting for a recording with "{name}".', flush=True)


def sockets_dir() -> Path:
    """The folder of this user's sockets of Scopewright."""
    if own := os.environ.get("WW_RUNTIME_DIR"):
        return Path(own) / "ww" / "scopewright"
    if sys.platform == "darwin":
        return Path(tempfile.gettempdir()) / "ww" / "scopewright"
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    return (Path(runtime) / "ww" if runtime else Path(f"/tmp/ww-{os.getuid()}")) / "scopewright"


def connect(window: int | None) -> socket.socket:
    """The connection to a window of Scopewright: the one named, or the only one that runs."""
    found: dict[int, socket.socket] = {}
    for number in [window] if window else range(1, WINDOWS_MAX + 1):
        stream = socket.socket(socket.AF_UNIX)
        try:
            stream.connect(str(sockets_dir() / f"mcp_{number}.sock"))
            found[number] = stream
        except OSError:
            stream.close()  # no such window, or a socket left by one that is gone
    if len(found) == 1:
        return next(iter(found.values()))
    for stream in found.values():
        stream.close()
    if found:
        raise Ended(f"Several windows of Scopewright run: name one with --window {'|'.join(map(str, found))}")
    raise Ended("Scopewright does not run here, or its setting mcp.socket is off.")


def main() -> int:
    parser = argparse.ArgumentParser(description="Moves the playheads of Scopewright and of the Rerun viewer together.")
    parser.add_argument("--window", type=int, help="number of the Scopewright window, where several run")
    parser.add_argument("--project", type=int, help="number of the open project; without it the one in front")
    parser.add_argument("--timeline", default="utc", help="timeline of the viewer (default: %(default)s)")
    parser.add_argument(
        "--viewer", default="rerun+http://127.0.0.1:9876/relay", help="address of the viewer (default: %(default)s)"
    )
    args = parser.parse_args()

    signal.signal(signal.SIGTERM, signal.default_int_handler)
    scopewright = None
    try:
        viewer = Viewer(args.viewer, args.timeline)
        viewer.time()  # a viewer that does not run is told before anything moves
        scopewright = Scopewright(connect(args.window), args.project)
        print(f'Project {scopewright.project} "{scopewright.name}". Ctrl+C ends.', flush=True)
        Bridge(scopewright, viewer).run()
    except Ended as why:
        print(why, file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 0
    finally:
        if scopewright:
            scopewright.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
