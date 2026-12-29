"""Made-up OpenAir files."""

from pathlib import Path

# 9.8 km east of Montagne Noire airfield, from north to south.
EAST = "DP 43:42:00 N 002:06:36 E\nDP 43:42:00 N 002:18:00 E\nDP 43:06:00 N 002:18:00 E\nDP 43:06:00 N 002:06:36 E\n"
# All around the airfield.
AROUND = "V X=43:24:23 N 001:59:21 E\nDC 1\n"


def zone(
    name: str = "WALL",
    kind: str = "D",
    floor: str = "SFC",
    ceiling: str = "FL 195",
    outline: str = EAST,
    more: str = "",
) -> str:
    return f"AC {kind}\n{more}AN {name}\nAL {floor}\nAH {ceiling}\n{outline}\n"


def write_airspace(path: Path, *zones: str) -> Path:
    path.write_text("* Made up\n" + "".join(zones), encoding="utf-8")
    return path
