"""Prints the runs of a project, with the range and mean of its samples and the number of its events.

It only reads, so the project may be open in Scopewright, or be recorded into, meanwhile.
"""

import argparse

import numpy as np
import scopewright as sw


def main():
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("project", help="the project's file, NAME.wwt, with its folder NAME.files beside it")
    project = sw.open(arguments.parse_args().project)

    for run in project:
        print(run.name if run.finished else f"{run.name}, not finished")
        for track in run:
            if track.kind == "samples":
                samples = track.samples()
                # one row for each channel, also when there is only one
                for channel, values in zip(samples.channels, np.atleast_2d(samples.scaled())):
                    if values.size:
                        spread = f"{values.min():g} to {values.max():g}, mean {values.mean():g} {samples.unit}"
                        print(f"  {track.name} {channel}: {values.size} samples, {spread}")
                for gap in samples.gaps:
                    print(f"  {track.name}: not recorded for {gap.duration_ns / 1e9:g} s from {gap.start_ns / 1e9:g} s")
            elif track.kind == "events":
                events = track.events()
                print(f"  {track.name}: {len(events)} events with {', '.join(events.names)}")


if __name__ == "__main__":
    main()
