"""Made-up XCSoar map files, so that tests need no download."""

import io
import struct
import zipfile
from pathlib import Path

import numpy as np
from PIL import Image

STEP = 0.0025
TILE = 64


def write_xcm(path: Path, heights_m: np.ndarray, west: float, north: float, world: str = "") -> Path:
    """A map file like those of XCSoar's generator: signed heights in tiles, and a world file."""
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("terrain.jp2", _tiled_picture(heights_m.astype(np.int16)))
        archive.writestr("terrain.j2w", world or f"{STEP}\n0.0\n0.0\n-{STEP}\n{west}\n{north}\n")
    return path


def _tiled_picture(heights_m: np.ndarray) -> bytes:
    """Join pictures of one tile each, because Pillow garbles the tiles of 16-bit pictures that it writes."""
    height, width = heights_m.shape
    corners = [(top, left) for top in range(0, height, TILE) for left in range(0, width, TILE)]
    tiles = [_picture(heights_m[top : top + TILE, left : left + TILE]) for top, left in corners]
    header = tiles[0][: tiles[0].index(b"\xff\x90")]
    size = struct.pack(">8I", width, height, 0, 0, TILE, TILE, 0, 0)
    parts = [header[:8], size, header[40:]]
    for number, tile in enumerate(tiles):
        start = tile.index(b"\xff\x90")
        parts += [tile[start : start + 4], struct.pack(">H", number), tile[start + 6 : -2]]
    return b"".join([*parts, b"\xff\xd9"])


def _picture(heights_m: np.ndarray) -> bytes:
    file = io.BytesIO()
    # Pillow writes the bits as they are, and only the header says that they are signed.
    unsigned = np.ascontiguousarray(heights_m).view(np.uint16)
    Image.fromarray(unsigned).save(file, "JPEG2000", signed=True, irreversible=False, no_jp2=True)
    return file.getvalue()
