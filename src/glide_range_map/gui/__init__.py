"""glide-range-map-gui: a page in the browser to set up a map, see it and download it.

Built with NiceGUI, an optional extra. Its code follows the llms.md shipped in the installed nicegui package.
"""

import sys

INSTALL = 'The interface needs the "gui" extra: uv sync --extra gui'


def main() -> None:
    try:
        from .app import start  # noqa: PLC0415  the extra may be missing: say so, rather than fail on import
    except ImportError as error:
        # Only the extra's own packages: any other import that fails is a bug to show.
        if (error.name or "").split(".")[0] not in {"nicegui", "pypdfium2", "platformdirs"}:
            raise
        sys.stderr.write(INSTALL + "\n")
        sys.exit(1)
    start()
