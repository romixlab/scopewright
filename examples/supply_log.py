"""Steps a supply and puts its voltage on the timeline of the open Scopewright, with a verdict for each step.

The supply is a made one: in a real test, `set_volts` and `read_volts` talk to the instrument.
"""

import time

import scopewright as sw

SETTLED = 0.05  # volts from the setpoint


class Supply:
    """A supply that settles within some tens of milliseconds."""

    def __init__(self):
        self.setpoint = self.rail = 0.0

    def set_volts(self, volts):
        self.setpoint = volts

    def read_volts(self):
        self.rail += (self.setpoint - self.rail) * 0.2
        return self.rail


def main():
    supply = Supply()
    # waits up to 10 s for the app, then fails with a WaitedError
    with sw.record("supply log", wait=10) as bench:
        for volts in (1.8, 3.3, 5.0):
            supply.set_volts(volts)
            bench.log("setpoint", volts * sw.V)
            for _ in range(40):
                measured = supply.read_volts()
                bench.log("rail", measured * sw.V)
                time.sleep(0.002)
            passed = abs(measured - volts) < SETTLED
            bench.log("verdict", "passed" if passed else "failed")
            print(f"{'PASS' if passed else 'FAIL'} {volts} V: {measured:.3f} V")


if __name__ == "__main__":
    main()
