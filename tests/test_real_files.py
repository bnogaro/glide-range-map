"""Checks on published files, pinned to fixed versions where the publisher keeps them.

The files are downloaded, not stored here, because they carry no licence.
Run with: uv run pytest -m network
"""

import urllib.request
from collections.abc import Callable
from pathlib import Path

import numpy as np
import pytest

from glide_range_map.airspace import read_airspace
from glide_range_map.sites import SiteFile, find_duplicates, read_sites
from glide_range_map.terrain import Box, read_terrain

type Download = Callable[[str], SiteFile]

RAW = "https://raw.githubusercontent.com"
ALPS = f"{RAW}/planeur-net/outlanding/bd3864fcf6120c7cd0cf708f2a348189d29b3601/guide_aires_securite"
FRANCE = (
    f"{RAW}/XCSoar/xcsoar-data-content/16b6d536cf55204725884f678e4e45c13c61ab7d"
    "/data/content/waypoint/country/FR-WPT-National-XCSoar.cup"
)
AIRSPACE = f"{RAW}/planeur-net/airspace/4d4ab576364ca8f2b886efbb2fa2bc7ef669d96a/france.txt"
# XCSoar publishes only the current version.
TERRAIN = "https://download.xcsoar.org/source/map/region/FRA_SW_HighRes.xcm"

pytestmark = pytest.mark.network


@pytest.fixture(scope="module")
def download(tmp_path_factory: pytest.TempPathFactory) -> Download:
    folder = tmp_path_factory.mktemp("downloads")

    def fetch(url: str) -> SiteFile:
        path = folder / url.rsplit("/", 1)[1]
        if not path.exists():
            urllib.request.urlretrieve(url, path)  # noqa: S310 - only the https addresses above
        return read_sites(path)

    return fetch


@pytest.mark.parametrize("extension", [".cup", ".cupx"])
def test_alps_guide(download: Download, extension: str) -> None:
    loaded = download(ALPS + extension)
    assert len(loaded.sites) == 135
    assert len(loaded.skipped) == 1


def test_france_file(download: Download) -> None:
    loaded = download(FRANCE)
    assert len(loaded.sites) == 1482
    assert loaded.not_landable == 4806 - 1482
    assert loaded.skipped == []


def test_both_files_describe_the_same_fields(download: Download) -> None:
    pairs = find_duplicates(download(ALPS + ".cup").sites, download(FRANCE).sites)
    differing = [p for p in pairs if (p.elevation_difference_m or 0) >= 20]
    assert len(pairs) == 131
    assert any("Nossage" in p.first.name for p in differing)


def test_xcsoar_terrain(tmp_path: Path) -> None:
    path = tmp_path / "terrain.xcm"
    urllib.request.urlretrieve(TERRAIN, path)
    terrain = read_terrain(path, Box(1.3, 43.0, 2.6, 43.8))
    # Pic de Nore, 1211 m, and Montagne Noire airfield, 447 m.
    summit, airfield = terrain.highest_m(np.array([2.4636, 1.98917]), np.array([43.4236, 43.40638]))
    assert 1190 <= summit <= 1215
    assert 435 <= airfield <= 465


def test_france_airspace(tmp_path: Path) -> None:
    path = tmp_path / "france.txt"
    urllib.request.urlretrieve(AIRSPACE, path)  # noqa: S310 - https, above
    zones = read_airspace(path)
    assert len(zones) == 1593
    # Glider sectors, which the file gives the class G or E.
    assert sum(zone.group == "GSEC" for zone in zones) == 162
    assert next(zone for zone in zones if zone.name.startswith("LF-R3103A")).group in {"R", "GSEC"}
