"""The folder where added files are kept, so that the next start finds them again."""

import json
import shutil
from collections.abc import Mapping, Sequence
from dataclasses import asdict
from pathlib import Path

from platformdirs import user_data_path

from glide_range_map.charts import ChartSheet, file_digest
from glide_range_map.placement import ControlPoint


def folder() -> Path:
    return user_data_path("glide-range-map", appauthor=False)


def file_path(name: str) -> Path:
    """Where a file of this name is kept. A name from a browser or a settings file never leads out of the folder."""
    return folder() / "files" / (Path(name.replace("\\", "/")).name or "unnamed")


def keep_placed(page: Path, name: str, sheet: ChartSheet, points: Sequence[ControlPoint]) -> None:
    """Keep a chart that the user placed, with its position beside it."""
    target = file_path(name)
    target.parent.mkdir(parents=True, exist_ok=True)
    # The points are kept too: they show how a placement was made.
    position = {"digest": file_digest(page), "sheet": asdict(sheet), "points": [asdict(point) for point in points]}
    shutil.move(page, target)
    _write(_position(target), position)


def read_placed(chart: Path) -> ChartSheet | None:
    """The position the user gave to exactly this file, or None. A position for another file would mislead."""
    try:
        data = json.loads(_position(chart).read_text(encoding="utf-8"))
        sheet = ChartSheet(**data["sheet"])
        return sheet if data["digest"] == file_digest(chart) else None
    except (OSError, ValueError, TypeError, KeyError):
        return None


def _position(chart: Path) -> Path:
    return chart.with_name(f"{chart.name}.position.json")


def read_last() -> dict[str, object] | None:
    """The settings of the last map, or None when there are none that can be read."""
    try:
        data = json.loads(_last().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return data if isinstance(data, dict) else None


def write_last(data: dict[str, object]) -> None:
    _write(_last(), data)


def _write(path: Path, data: Mapping[str, object]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    # Replaced whole, so that a crash never leaves half a file.
    partial = path.with_suffix(".part")
    partial.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    partial.replace(path)


def _last() -> Path:
    return folder() / "last.json"
