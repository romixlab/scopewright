"""One of each unit a bench needs most: `3.3 * sw.V`. Any other is `sw.Quantity("1 N·m")`."""

from typing import Final

from ._scopewright import Quantity

__all__ = [
    "A",
    "Hz",
    "K",
    "N",
    "Ohm",
    "Pa",
    "V",
    "W",
    "kHz",
    "kOhm",
    "kV",
    "mA",
    "mV",
    "mW",
    "ms",
    "s",
    "uA",
    "uV",
    "us",
]

V: Final = Quantity("1 V")
kV: Final = Quantity("1 kV")
mV: Final = Quantity("1 mV")
uV: Final = Quantity("1 uV")
A: Final = Quantity("1 A")
mA: Final = Quantity("1 mA")
uA: Final = Quantity("1 uA")
W: Final = Quantity("1 W")
mW: Final = Quantity("1 mW")
Ohm: Final = Quantity("1 Ω")
kOhm: Final = Quantity("1 kΩ")
Hz: Final = Quantity("1 Hz")
kHz: Final = Quantity("1 kHz")
s: Final = Quantity("1 s")
ms: Final = Quantity("1 ms")
us: Final = Quantity("1 us")
K: Final = Quantity("1 K")
N: Final = Quantity("1 N")
Pa: Final = Quantity("1 Pa")
