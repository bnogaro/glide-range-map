"""The folder where added files are kept, so that the next start finds them again."""

import json
from pathlib import Path

from platformdirs import user_data_path


def folder() -> Path:
    return user_data_path("glide-range-map", appauthor=False)


def file_path(name: str) -> Path:
    """Where a file of this name is kept. A name from a browser or a settings file never leads out of the folder."""
    return folder() / "files" / (Path(name.replace("\\", "/")).name or "unnamed")


def read_last() -> dict[str, object] | None:
    """The settings of the last map, or None when there are none that can be read."""
    try:
        data = json.loads(_last().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return data if isinstance(data, dict) else None


def write_last(data: dict[str, object]) -> None:
    path = _last()
    path.parent.mkdir(parents=True, exist_ok=True)
    # Replaced whole, so that a crash never leaves half a file.
    partial = path.with_suffix(".part")
    partial.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    partial.replace(path)


def _last() -> Path:
    return folder() / "last.json"
