"""Read the projects of Scopewright without the app.

>>> import scopewright as sw
>>> project = sw.open("bench.wwt")
>>> samples = project["first run"]["ch 1"].samples(2.0, 5.0)
>>> samples.scaled(), samples.unit, samples.rate
"""

from ._errors import (
    AmbiguousNameError,
    DamagedError,
    DamageWarning,
    FileReadError,
    GapWarning,
    MissingFileError,
    RefusedError,
    ScopewrightError,
    ScopewrightWarning,
    TooMuchError,
    UnfinishedError,
    UnfinishedWarning,
    UnknownNameError,
)
from ._scopewright import (
    Columns,
    Data,
    Entry,
    Events,
    File,
    Gap,
    Grid,
    GridAxis,
    Note,
    Overview,
    Project,
    Run,
    Samples,
    Table,
    Track,
    __version__,
    open,
)

__all__ = [
    "AmbiguousNameError",
    "Columns",
    "DamageWarning",
    "DamagedError",
    "Data",
    "Entry",
    "Events",
    "File",
    "FileReadError",
    "Gap",
    "GapWarning",
    "Grid",
    "GridAxis",
    "MissingFileError",
    "Note",
    "Overview",
    "Project",
    "RefusedError",
    "Run",
    "Samples",
    "ScopewrightError",
    "ScopewrightWarning",
    "Table",
    "TooMuchError",
    "Track",
    "UnfinishedError",
    "UnfinishedWarning",
    "UnknownNameError",
    "__version__",
    "open",
]
