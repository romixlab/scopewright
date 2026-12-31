"""The exceptions and warnings of the package."""


class ScopewrightError(Exception):
    """What the package raises: the base of every exception below."""


class DamagedError(ScopewrightError):
    """Bytes of the project do not read or contradict each other."""


class UnfinishedError(ScopewrightError):
    """A part is not there yet: it is still written, or its writer went away."""


class RefusedError(ScopewrightError, ValueError):
    """The call does not fit what it was made on: events of a track of samples, a stop before the start."""


class TooMuchError(ScopewrightError, ValueError):
    """More was asked for than one read gives. The message names the most."""


class FileReadError(ScopewrightError, OSError):
    """The system refused a file."""


class MissingFileError(FileReadError, FileNotFoundError):
    """The project, or a file beside it that holds its samples, is not there."""


class UnknownNameError(ScopewrightError, KeyError):
    """Nothing has the name asked for. The message lists what there is."""

    # KeyError shows its message quoted
    __str__ = Exception.__str__


class AmbiguousNameError(ScopewrightError, KeyError):
    """Several things have the name asked for. The message says how to reach each."""

    __str__ = Exception.__str__


class NotConnectedError(ScopewrightError, ConnectionError):
    """No running Scopewright takes the program. The message says why, and to start the app where there is none."""


class WaitedError(ScopewrightError, TimeoutError):
    """With `record`: the app took nothing for as long as a call waits."""


class LostError(ScopewrightError):
    """With `record`: values did not reach the timeline. The message says why."""


class ScopewrightWarning(UserWarning):
    """What the package warns of: the base of every warning below."""


class GapWarning(ScopewrightWarning):
    """Nothing was recorded over a part of what was read."""


class UnfinishedWarning(ScopewrightWarning):
    """What was read may still grow, or its writer went away before the end."""


class DamageWarning(ScopewrightWarning):
    """A part of the project does not read; the rest was given."""


class DroppedWarning(ScopewrightWarning):
    """With `live`: values were dropped, as the app is away or slow. `dropped` counts them, `trouble` says why."""
