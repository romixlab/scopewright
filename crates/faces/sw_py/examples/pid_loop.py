"""A PID loop at 200 Hz that keeps a heater at its setpoint, with every term on the timeline.

`sw.live` never holds the loop up: with the app closed the loop goes on, and the values are dropped and counted.
"""

import argparse
import time
from dataclasses import dataclass

import scopewright as sw

STEP = 0.005  # seconds


@dataclass
class Pid:
    """The terms of the last step."""

    p: float = 0.0
    i: float = 0.0
    d: float = 0.0

    def step(self, error, before):
        self.p = 0.08 * error
        self.i = min(max(self.i + 0.05 * error * STEP, 0.0), 1.0)
        self.d = 0.002 * (error - before) / STEP
        return min(max(self.p + self.i + self.d, 0.0), 1.0)


def main():
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("--steps", type=int, default=4000, help="how many steps the loop makes")
    steps = arguments.parse_args().steps

    bench = sw.live("heater")
    pid, measured, before = Pid(), 293.0, 0.0
    for step in range(steps):
        setpoint = 313.0 if step < steps // 2 else 333.0
        error = setpoint - measured
        power = pid.step(error, before)
        before = error
        measured += (power * 60 - (measured - 293.0) * 0.5) * STEP

        bench.log("heater", {"setpoint": setpoint * sw.K, "measured": measured * sw.K, "power": power, "pid": pid})
        time.sleep(STEP)
    bench.close()
    print(f"{steps} steps, {bench.dropped} values dropped")


if __name__ == "__main__":
    main()
