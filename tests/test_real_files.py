"""Checks on published files, pinned to fixed versions.

The files are downloaded, not stored here, because they carry no licence.
Run with: uv run pytest -m network
"""

import urllib.request
from collections.abc import Callable

import pytest

from glide_range_map.sites import SiteFile, find_duplicates, read_sites

type Download = Callable[[str], SiteFile]

RAW = "https://raw.githubusercontent.com"
ALPS = f"{RAW}/planeur-net/outlanding/bd3864fcf6120c7cd0cf708f2a348189d29b3601/guide_aires_securite"
FRANCE = (
    f"{RAW}/XCSoar/xcsoar-data-content/16b6d536cf55204725884f678e4e45c13c61ab7d"
    "/data/content/waypoint/country/FR-WPT-National-XCSoar.cup"
)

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
