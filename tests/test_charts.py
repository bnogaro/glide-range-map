import hashlib
from pathlib import Path

import pytest

from glide_range_map.charts import KNOWN_SHEETS, ChartError, identify_chart

TOULOUSE = next(sheet for sheet in KNOWN_SHEETS.values() if "Toulouse" in sheet.title)


def test_unknown_chart_is_refused(tmp_path: Path) -> None:
    path = tmp_path / "other.pdf"
    path.write_bytes(b"another edition")
    with pytest.raises(ChartError, match="not been positioned yet"):
        identify_chart(path)


def test_known_chart_is_found_by_its_content(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    path = tmp_path / "renamed.pdf"
    path.write_bytes(b"chart")
    monkeypatch.setitem(KNOWN_SHEETS, hashlib.sha256(b"chart").hexdigest(), TOULOUSE)
    assert identify_chart(path) is TOULOUSE


@pytest.mark.parametrize(
    ("lat", "lon", "x", "y"),
    [
        # Centres of the airfield symbols measured on the PDF, from its top left corner.
        (43.40638, 1.98917, 1874.9, 1387.8),  # LFMG Montagne Noire
        (44.17472, 0.59055, 619.7, 392.3),  # LFBA Agen, north-west
        (44.40750, 2.48333, 2337.2, 130.9),  # LFCR Rodez, north-east
        (43.76888, -0.03472, 33.3, 883.8),  # LFCN Nogaro, west edge
        (43.09055, 1.69583, 1598.9, 1781.6),  # LFDJ Pamiers, south edge
        (43.17500, 2.73278, 2557.3, 1684.7),  # LFMZ Lezignan, south-east
        (43.58778, 1.49862, 1428.4, 1152.2),  # LFCL Toulouse Lasbordes
    ],
)
def test_toulouse_position_matches_the_printed_airfields(lat: float, lon: float, x: float, y: float) -> None:
    east, north = TOULOUSE.transformer().transform(lon, lat)
    printed_east = TOULOUSE.east + x * TOULOUSE.metres_per_point
    printed_north = TOULOUSE.north - y * TOULOUSE.metres_per_point
    # 0.5 mm on paper is 125 m on the ground.
    assert abs(east - printed_east) < 125
    assert abs(north - printed_north) < 125
