"""A supply test: step the setpoint, watch the rail settle, and miss nothing on the timeline.

The supply is a made one. In a test of a real one, `set_volts` and `read_volts` talk to the instrument.
"""

import argparse
import logging
import random
import time

import scopewright as sw


class Supply:
    """A supply that settles within some tens of milliseconds."""

    def __init__(self):
        self.setpoint = self.rail = 0.0

    def set_volts(self, volts):
        self.setpoint = volts

    def read_volts(self):
        self.rail += (self.setpoint - self.rail) * 0.2
        return self.rail + random.gauss(0, 0.002)


def main():
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("--readings", type=int, default=50, help="how many readings at each step")
    readings = arguments.parse_args().readings
    log = logging.getLogger("supply")
    log.setLevel(logging.INFO)

    supply = Supply()
    with sw.record("supply test") as bench:
        log.addHandler(bench.handler())
        for volts in (1.8, 3.3, 5.0):
            bench.log("state", "settling")
            bench.log("setpoint", volts * sw.V)
            supply.set_volts(volts)
            for _ in range(readings):
                measured = supply.read_volts()
                bench.log("rail", measured * sw.V)
                time.sleep(0.002)
            passed = abs(measured - volts) < 0.05
            bench.log("state", "passed" if passed else "failed")
            log.info("%.1f V: %.3f V measured", volts, measured)


if __name__ == "__main__":
    main()
